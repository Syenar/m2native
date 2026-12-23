//! Fog of war, CPU side: Majesty2.exe `Game::FogOfWar`, `Game::FogVisor` and
//! `M2Fogmap`, render.dll `xRender::xFog::eLayerFogmap`. See docs/render/fog.md.
//!
//! A mission has two kinds of map, both spanning the map's `haze` clipper box:
//! * the render map, 256x256 bytes that the scene shaders sample (`FOGMAP`),
//!   redrawn every frame from discs, blurred and accumulated
//!   ([`FogOfWar::frame`], render.dll 0x1003f120);
//! * per kingdom, a 512x512 explored map that game logic asks
//!   ([`FogOfWar::fogged`], Majesty2.exe 0x59bda0). Cells never clear.
//!
//! The render map holds what D3D9 put in it: texel (i, j) is the coverage at
//! world `min + (i, j) * size / 256`, because D3D9 pixel centres sit on whole
//! coordinates. Sampled with `uv = (p - min) / size` it shows the game's
//! half-texel shift, so the shader adds no offset.
//!
//! The explored maps follow the game's x87 arithmetic (53-bit, done in f64
//! here) and `_ftol` truncation (0x7f3840).

// The negated and split compares keep the game's NaN paths.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::manual_range_contains)]

use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::{Mat4, Vec4};
use m2_sdl::{Document, Node, Value};
use m2_vfs::Vfs;
use m2_world::Instances;

/// Side of the render map (`map_size` forced to 0x100, Majesty2.exe 0x4d44bd).
pub const MAP_SIZE: usize = 256;
/// Side of a kingdom's explored map.
pub const CELLS: usize = 512;
/// Explored cells per side of a counting block (16x16 blocks).
const BLOCK: i32 = 32;
const BLOCKS: i32 = 16;

/// `r_fogAmount`, the least desaturation of fogged pixels: the cvar default
/// (render.dll 0x100a4c80); no shipped .con sets it.
pub const FOG_AMOUNT: f32 = 0.7;
/// `r_fogBrightness`, the brightness of unexplored ground: 0 from
/// `interface/cs/initialize.con` (cvar default 0.8, render.dll 0x100a4cb0).
pub const FOG_BRIGHTNESS: f32 = 0.0;
/// `r_fogHalfBrightness`, the weight of the accumulated map in the merge: 1
/// from initialize.con (cvar default 0.5), so explored ground looks seen.
pub const HALF_BRIGHTNESS: f32 = 1.0;
/// `Luminance` weights of the desaturation (shader/tools.inc).
pub const LUMA: [f32; 3] = [0.2125, 0.7154, 0.0721];
/// FogVisor radius when neither data nor a build area gives one
/// (Majesty2.exe 0x9bc400, stored by the constructor 0x59ad40).
pub const DEFAULT_RADIUS: f32 = 15.0;

/// Taps k = -3..=3 of `shader/postprocess/gauss_blur.hlsl`, each
/// `sampleWeight[k] * 0.42427`. Its `+1` and half-pixel steps land each tap
/// on a whole texel under D3D9's half-pixel rule. The weights sum to 1.0000044.
pub const BLUR_WEIGHTS: [f32; 7] = {
    const W: [f32; 7] = [0.227, 0.275, 0.414, 0.525, 0.414, 0.275, 0.227];
    let mut out = [0.0; 7];
    let mut i = 0;
    while i < 7 {
        out[i] = W[i] * 0.42427;
        i += 1;
    }
    out
};

/// The world box both maps cover.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    /// `None` unless `max > min` on both axes.
    pub fn new(min: [f32; 2], max: [f32; 2]) -> Option<Rect> {
        (max[0] > min[0] && max[1] > min[1]).then_some(Rect { min, max })
    }
}

/// `{"clippers" {"[auto]" ... {haze minx miny maxx maxy}}}` of a parsed `map`
/// file (eFog reads it once, scene.dll 0x100d0b52).
pub fn haze_rect(map: &Document) -> Option<Rect> {
    let clippers = map.nodes().find(|n| n.name.eq_ignore_ascii_case("clippers"))?;
    clippers.children().find_map(|set| {
        let f: Vec<f32> = set.child("haze")?.values().filter_map(Value::as_f64).map(|v| v as f32).collect();
        if f.len() < 4 {
            return None;
        }
        Rect::new([f[0], f[1]], [f[2], f[3]])
    })
}

/// A diplomacy relation (names at Majesty2.exe 0x898ae0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Neutral = 0,
    Enemy = 1,
    Ally = 2,
    Same = 3,
}

impl Relation {
    fn from_i64(v: i64) -> Relation {
        match v {
            1 => Relation::Enemy,
            2 => Relation::Ally,
            3 => Relation::Same,
            _ => Relation::Neutral,
        }
    }
}

/// `{kingdom {kingdomdescriptor "NAME"} {humanplayer 0|1}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Kingdom {
    pub name: String,
    pub human: bool,
}

/// The `{"diplomacy" ...}` block of a `.mi` (loaded by Majesty2.exe 0x557b20).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diplomacy {
    pub kingdoms: Vec<Kingdom>,
    /// `{relations {diplomacyrelation V} ...}`: the lower triangle row by row,
    /// (1,0), (2,0), (2,1), (3,0), ...
    pub relations: Vec<Relation>,
}

impl Diplomacy {
    pub fn parse(mi: &Document) -> Option<Diplomacy> {
        let d = mi.nodes().find(|n| n.name.eq_ignore_ascii_case("diplomacy"))?;
        let kingdoms = d
            .children()
            .filter(|c| c.name.eq_ignore_ascii_case("kingdom"))
            .map(|k| Kingdom {
                name: k.child("kingdomdescriptor").and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_owned(),
                human: k.child("humanplayer").and_then(|c| c.value(0)).and_then(Value::as_i64).unwrap_or(0) != 0,
            })
            .collect();
        let relations = d
            .child("relations")
            .map(|r| {
                r.children()
                    .filter(|c| c.name.eq_ignore_ascii_case("diplomacyrelation"))
                    .map(|c| Relation::from_i64(c.value(0).and_then(Value::as_i64).unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        Some(Diplomacy { kingdoms, relations })
    }

    /// The diplomacy of a mission folder's `.mi` (empty if it has none).
    pub fn load(vfs: &Vfs, mission_dir: &str) -> Result<Diplomacy> {
        let path = mission_file(vfs, mission_dir).with_context(|| format!("no .mi in {mission_dir}"))?;
        Ok(Diplomacy::parse(&parse_file(vfs, &path)?).unwrap_or_default())
    }

    /// Index of a kingdom by descriptor name (any case).
    pub fn find(&self, name: &str) -> Option<usize> {
        self.kingdoms.iter().position(|k| k.name.eq_ignore_ascii_case(name))
    }

    /// The first kingdom with `{humanplayer 1}`: the player in single-player
    /// missions (multiplayer maps mark several).
    pub fn human(&self) -> Option<usize> {
        self.kingdoms.iter().position(|k| k.human)
    }

    /// Relation of two kingdoms (Majesty2.exe 0x557310: row the larger index,
    /// column the smaller, `Same` on the diagonal). Missing entries are neutral.
    pub fn relation(&self, a: usize, b: usize) -> Relation {
        if a == b {
            return Relation::Same;
        }
        let (row, col) = (a.max(b), a.min(b));
        row.checked_mul(row - 1).and_then(|t| self.relations.get(t / 2 + col)).copied().unwrap_or(Relation::Neutral)
    }

    /// Whether `a` sees what `b` sees: the same kingdom or allies.
    pub fn shares_vision(&self, a: usize, b: usize) -> bool {
        matches!(self.relation(a, b), Relation::Same | Relation::Ally)
    }
}

/// A FogVisor at mission start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Visor {
    pub x: f32,
    pub y: f32,
    /// `multi * radius`, what both the disc and the explore use.
    pub radius: f32,
    /// Index into [`Diplomacy::kingdoms`]: the owner's EntityNationality fatherland.
    pub kingdom: usize,
    /// `{disabled}`: the disc is still drawn but nothing is explored (0x59b090
    /// tests the flag at 0x59b096, the disc code 0x59b190 does not).
    pub disabled: bool,
    /// Index into `Instances::entities`.
    pub entity: usize,
}

/// Both fog maps of a mission, seen as one kingdom.
pub struct FogOfWar {
    rect: Rect,
    diplomacy: Diplomacy,
    player: usize,
    /// `r_fogHalfBrightness`.
    pub half_brightness: f32,
    discs: Vec<[f32; 3]>,
    instant: Vec<u8>,
    temp: Vec<u8>,
    overall: Vec<u8>,
    merged: Vec<u8>,
    explored: Vec<ExploredMap>,
}

impl FogOfWar {
    /// Empty maps over `rect` for the kingdoms of `diplomacy`, seen as `player`
    /// (an index into its kingdoms).
    pub fn new(rect: Rect, diplomacy: Diplomacy, player: usize) -> FogOfWar {
        let n = MAP_SIZE * MAP_SIZE;
        FogOfWar {
            rect,
            explored: (0..diplomacy.kingdoms.len()).map(|_| ExploredMap::new()).collect(),
            diplomacy,
            player,
            half_brightness: HALF_BRIGHTNESS,
            discs: Vec::new(),
            instant: vec![0; n],
            temp: vec![0; n],
            overall: vec![0; n],
            merged: vec![0; n],
        }
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn player(&self) -> usize {
        self.player
    }

    pub fn diplomacy(&self) -> &Diplomacy {
        &self.diplomacy
    }

    /// Marks the cells within `r` of (x, y) explored for every kingdom that
    /// shares vision with `kingdom` (FogVisor 0x59b090, M2Fogmap 0x4d14a0).
    pub fn explore(&mut self, kingdom: usize, x: f32, y: f32, r: f32) {
        let rect = self.rect;
        for (k, m) in self.explored.iter_mut().enumerate() {
            if self.diplomacy.shares_vision(kingdom, k) {
                m.explore(&rect, x, y, r);
            }
        }
    }

    /// Queues a disc for the next [`frame`](Self::frame) if `kingdom` shares
    /// vision with the player (0x59b190).
    pub fn draw(&mut self, kingdom: usize, x: f32, y: f32, r: f32) {
        if self.diplomacy.shares_vision(kingdom, self.player) {
            self.discs.push([x, y, r]);
        }
    }

    /// Queues a disc for the next [`frame`](Self::frame) whatever its kingdom:
    /// for callers that keep their own diplomacy and filter visors themselves.
    pub fn disc(&mut self, x: f32, y: f32, r: f32) {
        self.discs.push([x, y, r]);
    }

    /// [`explore`](Self::explore) and [`draw`](Self::draw): a one-shot opener.
    pub fn reveal(&mut self, kingdom: usize, x: f32, y: f32, r: f32) {
        self.explore(kingdom, x, y, r);
        self.draw(kingdom, x, y, r);
    }

    /// One frame of a visor: its disc (redrawn every frame, inferred from the
    /// layer clearing `instant`) and its explore (the game explores on the
    /// first quant and on moves; exploring again is a no-op).
    pub fn visor(&mut self, v: &Visor) {
        self.draw(v.kingdom, v.x, v.y, v.radius);
        if !v.disabled {
            self.explore(v.kingdom, v.x, v.y, v.radius);
        }
    }

    /// Builds the render map from the queued discs, as eLayerFogmap
    /// (render.dll 0x1003f120): clear `instant`, draw the discs solid, blur it
    /// horizontally then vertically, then `merged = max(instant, overall *
    /// half_brightness)` and `overall = max(overall, instant)`
    /// (`shader/fogmap.hlsl`). Every pass stores 8-bit values.
    pub fn frame(&mut self) {
        self.instant.fill(0);
        for [x, y, r] in self.discs.drain(..) {
            fill_disc(&mut self.instant, &self.rect, x, y, r);
        }
        blur_pass(&self.instant, &mut self.temp, true);
        blur_pass(&self.temp, &mut self.instant, false);
        let hb = self.half_brightness;
        for ((m, o), &s) in self.merged.iter_mut().zip(self.overall.iter_mut()).zip(&self.instant) {
            *m = s.max(unorm(*o as f32 / 255.0 * hb));
            *o = (*o).max(s);
        }
    }

    /// Forgets the accumulated map (the layer's clear flag).
    pub fn clear_overall(&mut self) {
        self.overall.fill(0);
    }

    /// The map the scene samples: 256x256 bytes, one channel (the game reads
    /// alpha), rows from min y, column 0 at min x. Upload as R8Unorm; sample
    /// linear, clamp to edge, no mips (sampler s10).
    pub fn texture(&self) -> &[u8] {
        &self.merged
    }

    /// `[min_x, min_y, 1 / width, 1 / height]`: `uv = (p.xy - min) * scale`.
    pub fn uv_transform(&self) -> [f32; 4] {
        let Rect { min, max } = self.rect;
        [min[0], min[1], 1.0 / (max[0] - min[0]), 1.0 / (max[1] - min[1])]
    }

    /// [`uv_transform`](Self::uv_transform) as `uv = (m * vec4(p, 1)).xy`: the
    /// game's `worldToFogmap` (VS c96) in glam's column convention.
    pub fn world_to_fogmap(&self) -> Mat4 {
        let [mx, my, sx, sy] = self.uv_transform();
        Mat4::from_cols(
            Vec4::new(sx, 0.0, 0.0, 0.0),
            Vec4::new(0.0, sy, 0.0, 0.0),
            Vec4::ZERO,
            Vec4::new(-mx * sx, -my * sy, 0.0, 1.0),
        )
    }

    /// Whether (x, y) is unexplored for `kingdom` (Majesty2.exe 0x59bda0): its
    /// cell `trunc((p - min) / size * 512)` is outside the map or unset. False
    /// for a kingdom without a map, as the game answers without one.
    pub fn fogged(&self, kingdom: usize, x: f32, y: f32) -> bool {
        let Some(m) = self.explored.get(kingdom) else { return false };
        m.fogged(&self.rect, x, y)
    }
}

/// What decides an entity's fog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FogFlags {
    /// `{Flags "always_fog_visible"}` (landscape, water, stamps, patches).
    pub always_visible: bool,
    /// `{flags "not_fogable"}` (only the explore flags ship it).
    pub not_fogable: bool,
    /// The entity is the land itself (`xScene::xLand::eLand`), not a def flag.
    pub land: bool,
}

impl FogFlags {
    /// From def flag words in any case, such as `scene::DefInfo::flags`.
    pub fn from_flags<S: AsRef<str>>(flags: &[S]) -> FogFlags {
        let has = |w: &str| flags.iter().any(|f| f.as_ref().eq_ignore_ascii_case(w));
        FogFlags { always_visible: has("always_fog_visible"), not_fogable: has("not_fogable"), land: false }
    }
}

/// How an entity is drawn under fog once fades have settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityFog {
    /// VisibleByUser (Majesty2.exe 0x59ba70).
    pub draw: bool,
    /// UsingFog (0x59bba0): the draw samples the fog map (`FOGMAP`).
    pub shade: bool,
}

/// The entity rules, with `fogged` = [`FogOfWar::fogged`] for the player at
/// the entity. Ordinary entities are hidden in fog and drawn unshaded out of
/// it; always-visible ones and the land are drawn shaded; not_fogable ones
/// are drawn unshaded. The game fades between states at 1 opacity per second
/// (0x59d000).
pub fn entity_fog(flags: FogFlags, fogged: bool) -> EntityFog {
    let shade = if flags.always_visible || flags.land {
        true
    } else if flags.not_fogable {
        false
    } else {
        fogged
    };
    EntityFog { draw: !shade || flags.always_visible || flags.land || flags.not_fogable, shade }
}

/// `FOGMAP_APPLY` of `shader/fogofwar.inc` on the colour a scene pixel
/// shader computed (before haze), with `fog` the sampled map value (1 = seen).
pub fn apply_fog(rgb: [f32; 3], fog: f32) -> [f32; 3] {
    let lum_k = 1.0 - (fog + FOG_AMOUNT).min(1.0);
    let l = rgb[0] * LUMA[0] + rgb[1] * LUMA[1] + rgb[2] * LUMA[2];
    let k = FOG_BRIGHTNESS + (1.0 - FOG_BRIGHTNESS) * fog;
    rgb.map(|c| (c + (l - c) * lum_k) * k)
}

/// The `.mi` of a mission folder: `DIR/NAME.mi` for folder NAME, else the
/// first `.mi` in it (`campaign_01/12_trade_posts` holds `12_tradepost.mi`).
pub fn mission_file(vfs: &Vfs, mission_dir: &str) -> Option<String> {
    let dir = m2_vfs::normalize(mission_dir).trim_end_matches('/').to_owned();
    let own = format!("{dir}/{}.mi", dir.rsplit('/').next()?);
    if vfs.exists(&own) {
        return Some(own);
    }
    let prefix = format!("{dir}/");
    vfs.names()
        .into_iter()
        .find(|n| n.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/') && rest.ends_with(".mi")))
        .map(str::to_owned)
}

/// The FogVisors that show on the player's map at mission start: those of
/// `player`'s kingdom and its allies. `instances` are the entities of `map`
/// and the `.mi`; `find_def` maps an entity name to its `.def` path. A visor
/// needs a `{"FogVisor"}` extender (def or `.mi`), a position and an
/// EntityNationality fatherland naming a kingdom of `diplomacy`. Fields load
/// in order def, then the entity's inline `.mi` extenders, later keys winning
/// (ExtenderCreate scene.dll 0x10003e60 reuses an extender of the same name).
/// Autofog zones stay closed at start.
pub fn mission_visors(
    vfs: &Vfs,
    mission_dir: &str,
    instances: &Instances,
    find_def: &dyn Fn(&str) -> Option<String>,
    diplomacy: &Diplomacy,
    player: usize,
) -> Result<Vec<Visor>> {
    let path = mission_file(vfs, mission_dir).with_context(|| format!("no .mi in {mission_dir}"))?;
    let mi = parse_file(vfs, &path)?;
    let inline: HashMap<i64, &Node> =
        mi.nodes().filter(|n| n.name.eq_ignore_ascii_case("entity")).filter_map(|n| Some((n.value(1)?.as_i64()?, n))).collect();
    let mut defs: HashMap<String, FogDef> = HashMap::new();
    let mut out = Vec::new();
    for (i, e) in instances.entities.iter().enumerate() {
        let Some([x, y]) = e.xy else { continue };
        let def = defs.entry(e.def.to_ascii_lowercase()).or_insert_with(|| FogDef::load(vfs, find_def(&e.def).as_deref()));
        let node = e.id.and_then(|id| inline.get(&id).copied());
        let Some(v) = entity_visor(def, node, e.scale) else { continue };
        let Some(kingdom) = v.fatherland.as_deref().and_then(|k| diplomacy.find(k)) else { continue };
        if diplomacy.shares_vision(kingdom, player) {
            out.push(Visor { x, y, radius: v.radius, kingdom, disabled: v.disabled, entity: i });
        }
    }
    Ok(out)
}

/// One kingdom's explored map (M2Fogmap at kingdom +0x104): bytes at +8
/// indexed `ix * 512 + iy`, and per 32x32 block a count of set cells at
/// +0x40008 indexed `bx * 16 + by`. Cells never clear.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ExploredMap {
    cells: Vec<u8>,
    blocks: Vec<u32>,
    /// Cells set so far (the sum of the block counters).
    count: u32,
}

impl Default for ExploredMap {
    fn default() -> Self {
        ExploredMap::new()
    }
}

impl ExploredMap {
    pub fn new() -> ExploredMap {
        ExploredMap { cells: vec![0; CELLS * CELLS], blocks: vec![0; (BLOCKS * BLOCKS) as usize], count: 0 }
    }

    /// A map from the game's memory: `cells` (512 x 512, x-major) and the
    /// 16 x 16 block counters (`bx * 16 + by`), as an oracle recorded them.
    pub fn from_parts(cells: Vec<u8>, blocks: Vec<u32>) -> Option<ExploredMap> {
        (cells.len() == CELLS * CELLS && blocks.len() == (BLOCKS * BLOCKS) as usize).then(|| {
            let count = blocks.iter().sum();
            ExploredMap { cells, blocks, count }
        })
    }

    /// The block counters, `bx * 16 + by`.
    pub fn blocks(&self) -> &[u32] {
        &self.blocks
    }

    /// Cells explored so far; changes exactly when the map does.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Whether cell (`ix`, `iy`) is explored; false outside the map.
    pub fn is_set(&self, ix: usize, iy: usize) -> bool {
        ix < CELLS && iy < CELLS && self.cells[ix * CELLS + iy] != 0
    }

    /// Fogged (Majesty2.exe 0x59bda0) on this map: true when the cell
    /// `trunc((p - min) / size * 512)` is outside 0..511 or unset.
    pub fn fogged(&self, rect: &Rect, x: f32, y: f32) -> bool {
        let ix = cell(x as f64, rect.min[0], rect.max[0]);
        let iy = cell(y as f64, rect.min[1], rect.max[1]);
        if ix as u32 > 0x1ff || iy as u32 > 0x1ff {
            return true;
        }
        self.cells[ix as usize * CELLS + iy as usize] == 0
    }

    /// Majesty2.exe 0x4d14a0. Over the cells from `cell(p - r)` (inclusive) to
    /// `cell(p + r)` (exclusive), in blocks not yet full, sets each cell with
    /// `trunc(dx * sx)^2 + trunc(dy * sy)^2 <= r^2`, where (dx, dy) is the
    /// offset from the centre cell and `sx = 2r / (x1 - x0)` the cell size.
    pub fn explore(&mut self, rect: &Rect, x: f32, y: f32, r: f32) {
        let (x, y, r) = (x as f64, y as f64, r as f64);
        let cx_of = |v: f64| cell(v, rect.min[0], rect.max[0]);
        let cy_of = |v: f64| cell(v, rect.min[1], rect.max[1]);
        let (cx, cy) = (cx_of(x), cy_of(y));
        let (x0, x1, y0, y1) = (cx_of(x - r), cx_of(x + r), cy_of(y - r), cy_of(y + r));
        let sx = (r + r) / x1.wrapping_sub(x0) as f64;
        let sy = (r + r) / y1.wrapping_sub(y0) as f64;
        let r2 = r * r;
        for bx in (x0 / BLOCK).max(0)..(x1 / BLOCK + 1).min(BLOCKS) {
            for by in (y0 / BLOCK).max(0)..(y1 / BLOCK + 1).min(BLOCKS) {
                let b = (bx * BLOCKS + by) as usize;
                if self.blocks[b] >= (BLOCK * BLOCK) as u32 {
                    continue;
                }
                for ix in (bx * BLOCK).max(x0)..(bx * BLOCK + BLOCK).min(x1) {
                    let tx = ftol(ix.wrapping_sub(cx) as f64 * sx);
                    let row = ix as usize * CELLS;
                    for iy in (by * BLOCK).max(y0)..(by * BLOCK + BLOCK).min(y1) {
                        let c = &mut self.cells[row + iy as usize];
                        if *c != 0 {
                            continue;
                        }
                        let ty = ftol(iy.wrapping_sub(cy) as f64 * sy);
                        if (ty.wrapping_mul(ty).wrapping_add(tx.wrapping_mul(tx)) as f64) <= r2 {
                            *c = 1;
                            self.blocks[b] += 1;
                            self.count += 1;
                        }
                    }
                }
            }
        }
    }
}

/// `_ftol` (Majesty2.exe 0x7f3840, the SSE2 path): truncation toward zero;
/// NaN and out of range give 0x80000000.
fn ftol(v: f64) -> i32 {
    if v > -2147483649.0 && v < 2147483648.0 {
        v as i32
    } else {
        i32::MIN
    }
}

/// Explored cell of a coordinate: `trunc((v - min) / (max - min) * 512)`.
fn cell(v: f64, min: f32, max: f32) -> i32 {
    ftol((v - min as f64) / (max as f64 - min as f64) * CELLS as f64)
}

/// A value in 0..=1 stored to an 8-bit render target.
fn unorm(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// One pass of the 7-tap blur with clamp-to-edge addressing.
fn blur_pass(src: &[u8], dst: &mut [u8], horizontal: bool) {
    let unit: [f32; 256] = std::array::from_fn(|v| v as f32 / 255.0);
    let at = |q: usize| unit[src.get(q).copied().unwrap_or(0) as usize];
    let last = MAP_SIZE - 1;
    let mut acc = [0.0f32; MAP_SIZE];
    for j in 0..MAP_SIZE {
        acc.fill(0.0);
        // Taps add in order k = -3..=3 for every texel.
        for (k, w) in BLUR_WEIGHTS.iter().enumerate() {
            let tap = |c: usize| (c + k).saturating_sub(3).min(last);
            if horizontal {
                for (i, a) in acc.iter_mut().enumerate() {
                    *a += at(j * MAP_SIZE + tap(i)) * w;
                }
            } else {
                let row = tap(j) * MAP_SIZE;
                for (i, a) in acc.iter_mut().enumerate() {
                    *a += at(row + i) * w;
                }
            }
        }
        for (d, a) in dst.iter_mut().skip(j * MAP_SIZE).zip(&acc) {
            *d = unorm(*a);
        }
    }
}

/// Angle the game's disc mesh spans: the f32 literal 2pi (scene.dll 0x100d04d0).
const SECTOR_ANGLE: f32 = 6.283_185_5;

/// Outer ring of the game's sector mesh for a full circle (scene.dll
/// 0x100d20b0): `max(1, trunc(pi * r))` segments, the angle stepped in f32
/// from -pi while below pi + 1e-5, vertices `(cos a * r, sin a * r)` in f32.
/// The inner rings (r - 2, r - 4, ...) add no coverage. The angle is the
/// f32 2pi (6.2831855) that eAreaCircle::CreateMesh (scene.dll 0x100d04d0)
/// passes to CreateSectorMesh; 0x100d1f00 returns its half unchanged for a
/// circle, so the loop works with that f32 value, not the exact 2pi.
fn ring(r: f32) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    if !(r > 0.0) {
        return out;
    }
    let angle = SECTOR_ANGLE as f64;
    let rr = r as f64;
    let nseg = ftol(0.5 * angle * rr).max(1);
    let step = (angle * rr / nseg as f64 / rr) as f32;
    let end = (0.5 * angle + 1e-5f32 as f64) as f32;
    let mut a = (-0.5 * angle) as f32;
    loop {
        let (s, c) = (a as f64).sin_cos();
        out.push([(c as f32 as f64 * rr) as f32, (rr * s as f32 as f64) as f32]);
        let next = a as f64 + step as f64;
        a = next as f32;
        if !(next < end as f64) || out.len() > 1 << 16 {
            return out;
        }
    }
}

/// Draws a solid disc as D3D9 rasterised it into the 256x256 map: texel
/// (i, j) is set when world `min + (i, j) * size / 256` lies in the ring
/// polygon (edges inclusive). Under 3 segments the mesh has no area.
fn fill_disc(map: &mut [u8], rect: &Rect, x: f32, y: f32, r: f32) {
    let ring = ring(r);
    if ring.len() < 4 {
        return;
    }
    let n = MAP_SIZE as f64;
    let sx = n / (rect.max[0] as f64 - rect.min[0] as f64);
    let sy = n / (rect.max[1] as f64 - rect.min[1] as f64);
    let pts: Vec<[f64; 2]> = ring
        .iter()
        .map(|v| [(x as f64 + v[0] as f64 - rect.min[0] as f64) * sx, (y as f64 + v[1] as f64 - rect.min[1] as f64) * sy])
        .collect();
    if !pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
        return;
    }
    // Per row, the span between the leftmost and rightmost edge crossings
    // (the polygon is convex).
    let mut lo = [f64::INFINITY; MAP_SIZE];
    let mut hi = [f64::NEG_INFINITY; MAP_SIZE];
    for (k, a) in pts.iter().enumerate() {
        let b = &pts[(k + 1) % pts.len()];
        let (j0, j1) = (a[1].min(b[1]).ceil().max(0.0), a[1].max(b[1]).floor().min(n - 1.0));
        if !(j0 <= j1) {
            continue;
        }
        for j in j0 as usize..=j1 as usize {
            let (xa, xb) = if a[1] == b[1] {
                (a[0].min(b[0]), a[0].max(b[0]))
            } else {
                let t = a[0] + (j as f64 - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                (t, t)
            };
            lo[j] = lo[j].min(xa);
            hi[j] = hi[j].max(xb);
        }
    }
    for (j, (lo, hi)) in lo.iter().zip(&hi).enumerate() {
        let (i0, i1) = (lo.ceil().max(0.0), hi.floor().min(n - 1.0));
        if i0 <= i1 {
            map[j * MAP_SIZE + i0 as usize..=j * MAP_SIZE + i1 as usize].fill(255);
        }
    }
}

/// FogVisor fields (constructor Majesty2.exe 0x59ad40, loader 0x59afe0).
#[derive(Clone, Copy, Debug, PartialEq)]
struct VisorFields {
    radius: f32,
    /// A `radius` key was read (+0x2d); otherwise a build area sets it (0x59b310).
    explicit: bool,
    multi: f32,
    enabled: bool,
}

impl Default for VisorFields {
    fn default() -> Self {
        VisorFields { radius: DEFAULT_RADIUS, explicit: false, multi: 1.0, enabled: true }
    }
}

impl VisorFields {
    /// Keys match case-sensitively: the loader compares token strings.
    fn load(&mut self, n: &Node) {
        for c in n.children() {
            let v = c.value(0).and_then(Value::as_f64).map(|v| v as f32);
            match c.name.as_str() {
                "radius" => {
                    self.explicit = true;
                    if let Some(v) = v {
                        self.radius = v;
                    }
                }
                "disabled" => self.enabled = false,
                "multi" => {
                    if let Some(v) = v {
                        self.multi = v;
                    }
                }
                _ => {}
            }
        }
    }
}

/// What an entity type says about fog: its `.def` and its model's `.mdl`.
#[derive(Clone, Debug, PartialEq)]
pub struct FogDef {
    visor: Option<VisorFields>,
    fatherland: Option<String>,
    /// `{xform scale S}` of the def.
    scale: f32,
    /// Extent (half sizes) of the `build_area` obb2 zone, model units.
    build_area: Option<[f32; 2]>,
}

impl Default for FogDef {
    fn default() -> Self {
        FogDef { visor: None, fatherland: None, scale: 1.0, build_area: None }
    }
}

impl FogDef {
    /// The def at `path` and `DIR/NAME.mdl` beside it, the model the scene loads.
    pub fn load(vfs: &Vfs, path: Option<&str>) -> FogDef {
        let Some(path) = path else { return FogDef::default() };
        let Ok(def) = parse_file(vfs, path) else { return FogDef::default() };
        let mdl =
            path.rsplit_once('/').and_then(|(dir, _)| parse_file(vfs, &format!("{dir}/{}.mdl", dir.rsplit('/').next()?)).ok());
        FogDef::from_docs(&def, mdl.as_ref())
    }

    /// Model zones first, then the def's `{entity ...}` children.
    fn from_docs(def: &Document, mdl: Option<&Document>) -> FogDef {
        let mut d = FogDef::default();
        for n in mdl.into_iter().flat_map(|m| m.nodes()) {
            d.extender(n);
        }
        for root in def.nodes().filter(|n| n.name.eq_ignore_ascii_case("entity")) {
            for c in root.children() {
                if c.quoted_name {
                    d.extender(c);
                } else if c.name.eq_ignore_ascii_case("xform") {
                    let vals: Vec<&Value> = c.values().collect();
                    for kv in vals.chunks(2) {
                        if let [k, v] = kv {
                            if k.as_str().is_some_and(|k| k.eq_ignore_ascii_case("scale")) {
                                d.scale = v.as_f64().unwrap_or(1.0) as f32;
                            }
                        }
                    }
                } else if c.name.eq_ignore_ascii_case("scale") {
                    d.scale = c.value(0).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                }
            }
        }
        d
    }

    /// Applies one quoted extender node of a def, model or `.mi` entity.
    fn extender(&mut self, n: &Node) {
        if !n.quoted_name {
            return;
        }
        if n.name.eq_ignore_ascii_case("fogvisor") {
            self.visor.get_or_insert_with(VisorFields::default).load(n);
        } else if n.name.eq_ignore_ascii_case("entitynationality") {
            let k =
                n.child("fatherland").and_then(|f| f.child("kingdomdescriptor")).and_then(|c| c.value(0)).and_then(Value::as_str);
            if let Some(k) = k {
                self.fatherland = Some(k.to_owned());
            }
        } else if n.name.eq_ignore_ascii_case("zones") {
            for a in n.children().filter(|a| a.name.eq_ignore_ascii_case("area")) {
                if !a.value(0).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("build_area")) {
                    continue;
                }
                let ext: Vec<f32> = a
                    .child("obb2")
                    .and_then(|o| o.child("extent"))
                    .map(|e| e.values().filter_map(Value::as_f64).map(|v| v as f32).collect())
                    .unwrap_or_default();
                if let [ex, ey, ..] = ext[..] {
                    self.build_area = Some([ex, ey]);
                }
            }
        }
    }
}

/// An entity's FogVisor as it is used: `multi * radius` and the flag.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct VisorDef {
    /// `multi * radius` (0x59b12a), the disc and explore radius.
    pub radius: f32,
    /// `{disabled}`: drawn but exploring nothing.
    pub disabled: bool,
}

impl FogDef {
    /// Whether the def has a `{"FogVisor"}` extender (in the def or its model).
    pub fn has_visor(&self) -> bool {
        self.visor.is_some()
    }

    /// The visor of an entity of this def: `inline` is the `.mi` entity node
    /// whose quoted children (`{"fogvisor" ...}`) load after the def, `scale`
    /// the instance scale. None when neither has a FogVisor.
    pub fn visor(&self, inline: Option<&Node>, scale: f32) -> Option<VisorDef> {
        entity_visor(self, inline, scale).map(|v| VisorDef { radius: v.radius, disabled: v.disabled })
    }
}

struct EntityVisor {
    radius: f32,
    disabled: bool,
    fatherland: Option<String>,
}

/// An entity's visor: the def's fields with the `.mi` entity's inline
/// extenders on top. Without an explicit radius a build area gives
/// `2 * sqrt(ex^2 + ey^2)` of its world-sized extent (0x59b310); the extent is
/// scaled by the def scale and the instance `scale`.
fn entity_visor(def: &FogDef, inline: Option<&Node>, scale: f32) -> Option<EntityVisor> {
    let mut d = def.clone();
    for c in inline.into_iter().flat_map(|n| n.children()) {
        d.extender(c);
    }
    let v = d.visor?;
    let mut radius = v.radius;
    if let (false, Some([ex, ey])) = (v.explicit, d.build_area) {
        let s = d.scale as f64 * scale as f64;
        let (a, b) = ((ex as f64 * s) as f32 as f64, (ey as f64 * s) as f32 as f64);
        radius = (2.0 * (a * a + b * b).sqrt()) as f32;
    }
    Some(EntityVisor { radius: v.multi * radius, disabled: !v.enabled, fatherland: d.fatherland })
}

fn parse_file(vfs: &Vfs, path: &str) -> Result<Document> {
    let bytes = vfs.read(path).with_context(|| path.to_owned())?;
    m2_sdl::parse(&bytes).with_context(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(src: &str) -> Document {
        m2_sdl::parse(src.as_bytes()).expect("test SDL parses")
    }

    fn one_kingdom() -> Diplomacy {
        Diplomacy { kingdoms: vec![Kingdom { name: "player".into(), human: true }], relations: vec![] }
    }

    #[test]
    fn blur_weights() {
        let want = [0.09630929f32, 0.11667425, 0.17564778, 0.22274175, 0.17564778, 0.11667425, 0.09630929];
        for (w, x) in BLUR_WEIGHTS.iter().zip(want) {
            assert!((w - x).abs() < 1e-7, "{w} vs {x}");
        }
        let sum: f32 = BLUR_WEIGHTS.iter().sum();
        assert!((sum - 1.0000044).abs() < 2e-7, "{sum}");
    }

    #[test]
    fn blur_point_and_edges() {
        let n = MAP_SIZE * MAP_SIZE;
        let (mut map, mut temp) = (vec![0u8; n], vec![0u8; n]);
        map[100 * MAP_SIZE + 100] = 255;
        blur_pass(&map, &mut temp, true);
        // Row 100 after the horizontal pass: 255 * w, rounded.
        let row: Vec<u8> = (97..=103).map(|i| temp[100 * MAP_SIZE + i]).collect();
        assert_eq!(row, [25, 30, 45, 57, 45, 30, 25]);
        blur_pass(&temp, &mut map, false);
        assert_eq!(map[100 * MAP_SIZE + 100], 13); // round(57 * 0.22274)
        assert_eq!(map[97 * MAP_SIZE + 97], 2); // round(25 * 0.09631)
        assert_eq!(map[96 * MAP_SIZE + 100], 0);

        // Clamp to edge: white stays white; a white column 0 bleeds 0.611.
        let white = vec![255u8; n];
        blur_pass(&white, &mut temp, true);
        assert!(temp.iter().all(|&v| v == 255));
        let col: Vec<u8> = (0..n).map(|p| if p % MAP_SIZE == 0 { 255 } else { 0 }).collect();
        blur_pass(&col, &mut temp, true);
        assert_eq!(temp[5 * MAP_SIZE], 156);
        assert_eq!(temp[5 * MAP_SIZE + 3], 25);
        assert_eq!(temp[5 * MAP_SIZE + 4], 0);
    }

    #[test]
    fn ring_matches_the_mesh_rule() {
        let v = ring(10.0);
        assert_eq!(v.len(), 32); // trunc(pi * 10) = 31 segments, closed
        assert!((v[0][0] + 10.0).abs() < 1e-5 && v[0][1].abs() < 1e-5);
        let last = v[v.len() - 1];
        assert!((last[0] + 10.0).abs() < 1e-4 && last[1].abs() < 1e-3);
        assert_eq!(ring(0.9).len(), 3); // 2 segments: no area, not drawn
        assert!(ring(0.0).is_empty() && ring(f32::NAN).is_empty());
    }

    #[test]
    fn ring_uses_the_f32_two_pi() {
        // The mesh angle is the f32 6.2831855 (scene.dll 0x100d04d0). At r 129
        // its f32 step sum stops one vertex short of the closing one: 405
        // segments, 405 vertices. The exact 2pi would give 406.
        assert_eq!(SECTOR_ANGLE.to_bits(), 0x40c9_0fdb);
        assert_eq!(ring(129.0).len(), 405);
        assert_eq!(ring(50.0).len(), 158); // trunc(pi * 50) = 157, closed
    }

    #[test]
    fn disc_rasterization() {
        let rect = Rect::new([0.0, 0.0], [256.0, 256.0]).unwrap();
        let mut map = vec![0u8; MAP_SIZE * MAP_SIZE];
        fill_disc(&mut map, &rect, 100.0, 100.0, 10.0);
        let apothem = 10.0 * (std::f64::consts::PI / 31.0).cos();
        for j in 0..MAP_SIZE {
            for i in 0..MAP_SIZE {
                let d = ((i as f64 - 100.0).powi(2) + (j as f64 - 100.0).powi(2)).sqrt();
                let set = map[j * MAP_SIZE + i] == 255;
                if d < apothem - 1e-6 {
                    assert!(set, "({i}, {j}) inside");
                }
                if d > 10.0 + 1e-6 {
                    assert!(!set, "({i}, {j}) outside");
                }
            }
        }
        // Non-square texels: 2 x 1 world units. A diamond (4 segments, r 1.5)
        // at the world point of texel (50, 60) covers that texel and its
        // vertical neighbours.
        let rect = Rect::new([0.0, 0.0], [512.0, 256.0]).unwrap();
        let mut map = vec![0u8; MAP_SIZE * MAP_SIZE];
        fill_disc(&mut map, &rect, 100.0, 60.0, 1.5);
        let set: Vec<(usize, usize)> =
            (0..MAP_SIZE * MAP_SIZE).filter(|&p| map[p] != 0).map(|p| (p % MAP_SIZE, p / MAP_SIZE)).collect();
        assert_eq!(set, [(50, 59), (50, 60), (50, 61)]);
    }

    #[test]
    fn uv_on_non_square_rect() {
        let rect = Rect::new([-100.0, -50.0], [300.0, 150.0]).unwrap();
        let fog = FogOfWar::new(rect, one_kingdom(), 0);
        let [mx, my, sx, sy] = fog.uv_transform();
        let uv = |x: f32, y: f32| [(x - mx) * sx, (y - my) * sy];
        let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        assert!(close(uv(100.0, 50.0), [0.5, 0.5]));
        assert!(close(uv(-100.0, 150.0), [0.0, 1.0]));
        assert!(close(uv(0.0, 0.0), [0.25, 0.25]));
        let m = fog.world_to_fogmap() * Vec4::new(0.0, 0.0, 7.0, 1.0);
        assert!(close([m.x, m.y], [0.25, 0.25]) && m.w == 1.0);
        // The content of texel i sits at u = i / 256 (D3D9): half a texel
        // before the texel centre that a sampler reads.
        let x_of_texel_10 = rect.min[0] + 10.0 * 400.0 / 256.0;
        assert!((uv(x_of_texel_10, 0.0)[0] * 256.0 - 10.0).abs() < 1e-4);
        assert!(Rect::new([0.0, 0.0], [0.0, 1.0]).is_none());
    }

    #[test]
    fn explore_hand_computed() {
        // One world unit per cell: cell(v) = trunc(v), sx = sy = 1, r^2 = 4.
        let rect = Rect::new([0.0, 0.0], [512.0, 512.0]).unwrap();
        let mut m = ExploredMap::new();
        m.explore(&rect, 100.5, 200.5, 2.0);
        let set: Vec<(usize, usize)> = (0..CELLS * CELLS).filter(|&p| m.cells[p] != 0).map(|p| (p / CELLS, p % CELLS)).collect();
        let want = [
            (98, 200),
            (99, 199),
            (99, 200),
            (99, 201),
            (100, 198),
            (100, 199),
            (100, 200),
            (100, 201),
            (101, 199),
            (101, 200),
            (101, 201),
        ];
        assert_eq!(set, want); // cells 102 and 202 lie past the exclusive end
        assert_eq!(m.blocks[3 * 16 + 6], 11);
        assert_eq!(m.blocks.iter().sum::<u32>(), 11);
        m.explore(&rect, 100.5, 200.5, 2.0);
        assert_eq!(m.blocks[3 * 16 + 6], 11);

        // 300 units over 512 cells: x0 254, x1 257, sx 2/3, so offsets -2, -1, 0
        // truncate to -1, 0, 0 and only (-2, -2) fails r^2 = 1.
        let rect = Rect::new([-150.0, -150.0], [150.0, 150.0]).unwrap();
        let mut m = ExploredMap::new();
        m.explore(&rect, 0.0, 0.0, 1.0);
        let set: Vec<(usize, usize)> = (0..CELLS * CELLS).filter(|&p| m.cells[p] != 0).map(|p| (p / CELLS, p % CELLS)).collect();
        assert_eq!(set.len(), 8);
        assert!(!set.contains(&(254, 254)) && set.contains(&(254, 255)) && set.contains(&(256, 256)));
    }

    #[test]
    fn fogged_and_sharing() {
        let rect = Rect::new([0.0, 0.0], [512.0, 512.0]).unwrap();
        let names = ["player", "ally", "enemy", "friend_of_enemy"];
        let kingdoms = names.iter().map(|n| Kingdom { name: n.to_string(), human: *n == "player" }).collect();
        // (1,0) ally, (2,0) enemy, (2,1) enemy, (3,0) neutral, (3,1) neutral, (3,2) ally
        let relations = [2, 1, 1, 0, 0, 2].map(Relation::from_i64).to_vec();
        let dip = Diplomacy { kingdoms, relations };
        assert_eq!(dip.relation(2, 3), Relation::Ally);
        assert_eq!(dip.relation(0, 1), Relation::Ally);
        assert_eq!(dip.relation(3, 3), Relation::Same);
        assert_eq!(dip.relation(9, 1), Relation::Neutral);
        let mut fog = FogOfWar::new(rect, dip, 0);
        fog.reveal(1, 100.5, 200.5, 2.0); // the ally explores for itself and the player
        assert!(!fog.fogged(0, 100.5, 200.5) && !fog.fogged(1, 100.5, 200.5));
        assert!(fog.fogged(2, 100.5, 200.5) && fog.fogged(3, 100.5, 200.5));
        assert!(fog.fogged(0, 102.5, 200.5) && fog.fogged(0, 98.2, 199.5) && !fog.fogged(0, 98.2, 200.9));
        assert!(fog.fogged(0, -1.0, 200.5) && fog.fogged(0, 512.0, 200.5) && fog.fogged(0, f32::NAN, 0.0));
        assert!(!fog.fogged(7, 0.0, 0.0));
        fog.reveal(3, 300.0, 300.0, 5.0); // explores 3 and 2, draws nothing
        assert!(fog.fogged(0, 300.0, 300.0) && !fog.fogged(2, 300.0, 300.0));
        assert_eq!(fog.discs.len(), 1);
    }

    #[test]
    fn frames_accumulate() {
        let rect = Rect::new([0.0, 0.0], [256.0, 256.0]).unwrap();
        let mut fog = FogOfWar::new(rect, one_kingdom(), 0);
        fog.reveal(0, 128.0, 128.0, 20.0);
        fog.frame();
        let at = |f: &FogOfWar, i: usize, j: usize| f.texture()[j * MAP_SIZE + i];
        assert_eq!((at(&fog, 128, 128), at(&fog, 128, 160), at(&fog, 0, 0)), (255, 0, 0));
        let edge = at(&fog, 147, 128);
        assert!(edge > 0 && edge < 255, "{edge}");
        fog.frame(); // nothing drawn: the accumulated map shows at full weight
        assert_eq!(at(&fog, 128, 128), 255);
        assert_eq!(at(&fog, 147, 128), edge);
        fog.half_brightness = 0.5;
        fog.frame();
        assert_eq!(at(&fog, 128, 128), 128);
        fog.clear_overall();
        fog.frame();
        assert_eq!(at(&fog, 128, 128), 0);
    }

    #[test]
    fn diplomacy_from_sdl() {
        let mi = doc(r#"{"diplomacy"
            {kingdom {kingdomdescriptor "player"} {humanplayer 1}}
            {kingdom {kingdomdescriptor "Enemy"} {humanplayer 0}}
            {kingdom {kingdomdescriptor "neutral"} {humanplayer 0}}
            {relations {diplomacyrelation 1} {diplomacyrelation 0} {diplomacyrelation 2}}}"#);
        let d = Diplomacy::parse(&mi).unwrap();
        assert_eq!(d.kingdoms.len(), 3);
        assert_eq!((d.human(), d.find("enemy")), (Some(0), Some(1)));
        assert_eq!((d.relation(0, 1), d.relation(2, 0), d.relation(1, 2)), (Relation::Enemy, Relation::Neutral, Relation::Ally));
        assert!(d.shares_vision(2, 1) && !d.shares_vision(0, 1));
        assert!(Diplomacy::parse(&doc("{\"fog\" 0}")).is_none());
        let map = doc(r#"{"clippers" {"[auto]" {world -1 -1 1 1} {haze -211.9 -216.4 213.9 129.5}}}"#);
        assert_eq!(haze_rect(&map), Rect::new([-211.9, -216.4], [213.9, 129.5]));
    }

    #[test]
    fn entity_rules() {
        let plain = FogFlags::default();
        assert_eq!(entity_fog(plain, true), EntityFog { draw: false, shade: true });
        assert_eq!(entity_fog(plain, false), EntityFog { draw: true, shade: false });
        let always = FogFlags::from_flags(&["Always_Fog_Visible"]);
        assert!(always.always_visible && !always.not_fogable);
        assert_eq!(entity_fog(always, false), EntityFog { draw: true, shade: true });
        let not = FogFlags::from_flags(&["not_fogable".to_string()]);
        assert_eq!(entity_fog(not, true), EntityFog { draw: true, shade: false });
        let land = FogFlags { land: true, ..Default::default() };
        assert_eq!(entity_fog(land, true), EntityFog { draw: true, shade: true });
        assert_eq!(apply_fog([0.5, 0.25, 1.0], 1.0), [0.5, 0.25, 1.0]);
        assert_eq!(apply_fog([0.5, 0.25, 1.0], 0.0), [0.0; 3]);
        let half = apply_fog([0.4, 0.2, 0.8], 0.5);
        assert!((half[0] - 0.2).abs() < 1e-6 && (half[2] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn visor_fields_merge() {
        // Two FogVisor nodes merge, later keys winning; keys are case-sensitive.
        let def = doc(r#"{entity {"FogVisor"} {xform scale 0.5} {"EntityNationality"} {"FogVisor" {Radius 99} {multi 2}}}"#);
        let mdl = doc(r#"{bone "root"} {"zones" {area "build_area" {obb2 {center 1 2} {extent 3 4} {axis -1 0}} {rotate}}}"#);
        let d = FogDef::from_docs(&def, Some(&mdl));
        assert_eq!(d.scale, 0.5);
        assert_eq!(d.build_area, Some([3.0, 4.0]));
        let v = d.visor.unwrap();
        assert!(!v.explicit && v.multi == 2.0 && v.enabled);
        // No explicit radius: 2 * |(3, 4) * 0.5 * 2| = 10, times multi 2.
        let e = entity_visor(&d, None, 2.0).unwrap();
        assert_eq!((e.radius, e.fatherland), (20.0, None));
        let mi = doc(
            r#"{entity "x" 0x10 {position 1 2} {"entitynationality" {fatherland {kingdomdescriptor "player"} {humanplayer 0}}} {"fogvisor" {radius 7.5} {disabled}}}"#,
        );
        let node = mi.nodes().next();
        let e = entity_visor(&d, node, 1.0).unwrap();
        assert_eq!((e.radius, e.disabled, e.fatherland.as_deref()), (15.0, true, Some("player")));
        // A .mi zones override changes the build area.
        let mi = doc(
            r#"{entity "x" 0x11 {"zones" {disableobstacles}} {"zones" {area "build_area" {obb2 {center 0 0} {extent 6 8} {axis -1 0}}}}}"#,
        );
        let e = entity_visor(&d, mi.nodes().next(), 1.0).unwrap();
        assert_eq!(e.radius, 20.0); // 2 * |(3, 4)| * 2
        assert!(entity_visor(&FogDef::default(), None, 1.0).is_none());
    }

    fn install() -> Option<Vfs> {
        let dirs = [
            std::env::var("M2_GAME").ok(),
            Some(r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".to_owned()),
            Some(r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection".to_owned()),
        ];
        for d in dirs.into_iter().flatten() {
            if let Ok(v) = Vfs::mount_install(std::path::Path::new(&d), m2_vfs::Edition::Base) {
                return Some(v);
            }
        }
        eprintln!("no Majesty 2 install found; skipped");
        None
    }

    #[test]
    fn single_01_visors() {
        let Some(vfs) = install() else { return };
        let dir = "map/single_missions/single_01";
        let map = parse_file(&vfs, &format!("{dir}/map")).unwrap();
        let mi = parse_file(&vfs, &mission_file(&vfs, dir).unwrap()).unwrap();
        let mut inst = Instances::parse(&map);
        inst.entities.extend(Instances::parse(&mi).entities);
        let mut defs: HashMap<String, String> = HashMap::new();
        for n in vfs.names() {
            let Some((folder, name)) = n.strip_suffix(".def").and_then(|s| s.rsplit_once('/')) else { continue };
            if folder.rsplit('/').next() == Some(name) || !defs.contains_key(name) {
                defs.insert(name.to_owned(), n.to_owned());
            }
        }
        let find = |name: &str| defs.get(&name.to_ascii_lowercase()).cloned();
        let dip = Diplomacy::load(&vfs, dir).unwrap();
        let names: Vec<&str> = dip.kingdoms.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["player", "enemy", "bad_rough", "mage_side"]);
        let player = dip.human().unwrap();
        let visors = mission_visors(&vfs, dir, &inst, &find, &dip, player).unwrap();
        let mut seen: Vec<(String, f32)> = visors.iter().map(|v| (inst.entities[v.entity].def.clone(), v.radius)).collect();
        seen.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        eprintln!("{seen:?}");
        assert!(visors.iter().all(|v| v.kingdom == player && !v.disabled));
        let want = [
            ("castle", 50.0),
            ("guild_warrior", 19.5898),
            ("peasant_house1", 20.0),
            ("peasant_house1", 20.0),
            ("tower_guard", 17.0),
            ("tower_guard", 17.0),
        ];
        assert_eq!(seen.len(), want.len(), "{seen:?}");
        for ((d, r), (wd, wr)) in seen.iter().zip(want) {
            assert!(d == wd && (r - wr).abs() < 1e-4, "{d} {r}");
        }
        // The build-area rule gives the radius the editor saved in the .mi.
        let warrior = FogDef::load(&vfs, find("guild_warrior").as_deref());
        let r = entity_visor(&warrior, None, 1.0).unwrap().radius;
        assert!((r - 19.5898).abs() < 1e-4, "{r}");

        let rect = haze_rect(&map).unwrap();
        let mut fog = FogOfWar::new(rect, dip, player);
        for v in &visors {
            fog.visor(v);
        }
        fog.frame();
        let castle = visors.iter().find(|v| inst.entities[v.entity].def == "castle").unwrap();
        assert!(!fog.fogged(player, castle.x, castle.y) && fog.fogged(player, rect.max[0] - 1.0, rect.max[1] - 1.0));
        let [mx, my, sx, sy] = fog.uv_transform();
        let (i, j) = (((castle.x - mx) * sx * 256.0) as usize, ((castle.y - my) * sy * 256.0) as usize);
        assert_eq!(fog.texture()[j * MAP_SIZE + i], 255);
        assert!(fog.texture().contains(&0));

        let mp = Diplomacy::load(&vfs, "map/multiplayer_missions/mp_01").unwrap();
        assert_eq!((mp.kingdoms.len(), mp.human(), mp.relation(0, 1)), (3, Some(0), Relation::Enemy));
    }
}
