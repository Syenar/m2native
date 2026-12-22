//! Grass as the original lays it out (scene.dll `xLand::xGrass`).
//!
//! A map's `.grass` grid gives each cell a pattern of `set/grass.set` and a
//! variant; the variant picks one of the pattern's models. Each model is baked
//! once into model space (FUN_100affd0) and copied into every cell that uses
//! it: stood on the land normal, turned by the cell's rotation byte and set on
//! the land height (cluster update 0x100aa0e0). Cells are grouped in clusters
//! of 20 x 20 (0x100ab8d0); the game draws one primitive per cluster and sorts
//! clusters and cells by distance (`eManager::Paint` 0x100aabd0). See
//! docs/render/land.md.

use crate::vertex::Vertex;
use anyhow::{anyhow, Context, Result};
use m2_mesh::{MeshFile, VertexLayout};
use m2_sdl::Value;
use m2_terrain::{Grass, GrassCell, Heightmap};
use m2_vfs::Vfs;
use m2_world::Skeleton;
use std::collections::{HashMap, HashSet};

/// Cells per cluster side: a cell's cluster is `floor(cell / 20)` (0x100ab8d0).
pub const CLUSTER_CELLS: i32 = 20;
/// `r_grassDistance` as `interface/cs/initialize.con` sets it (the scene.dll
/// default is 100): clusters and cells farther from the camera are not drawn.
pub const GRASS_DISTANCE: f32 = 2000.0;
/// `r_grassTransparentMIP`: every mip level of a grass texture from this one
/// on is fully transparent (atlas setup in `eManager::Initialize` 0x100a9a60).
pub const TRANSPARENT_MIP: u32 = 4;
/// Radius of the sphere around a cell centre that Paint tests against the frustum.
pub const CELL_RADIUS: f32 = 2.0;
/// Rotation byte to radians: 2π/255 (the float at 0x10121bbc).
const ROTATION_STEP: f32 = 0.024_639_944;
/// The wind phase is the sine of 0.01 times the distance to this point.
const WIND_CENTER: [f32; 2] = [500.0, 500.0];
/// A cluster stays below 0x10000 vertices and triangles; a cell that would
/// pass either is dropped ("Too many polygons in grass cluster").
const CLUSTER_LIMIT: usize = 0x10000;

/// One pattern of `set/grass.set` (`ePatterns::GM_Create` 0x100b0370).
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    /// Entity names, lower case (FUN_10005ec0); variant `v` shows
    /// `models[min(v, len - 1)]` (`eManager::Load` 0x100a9d50).
    pub models: Vec<String>,
    /// `{dencity N}`, models per square metre for the editor; drawing ignores it.
    pub density: f32,
}

/// The patterns in file order; a cell's pattern index (after the `PMAP`
/// remap) points into this list.
pub fn load_patterns(vfs: &Vfs) -> Result<Vec<Pattern>> {
    let data = vfs.read("set/grass.set").context("set/grass.set")?;
    let doc = m2_sdl::parse(&data).map_err(|e| anyhow!("set/grass.set: {e}"))?;
    Ok(parse_patterns(&doc))
}

/// `{"name" {models {"model"} ...} {dencity N}}` nodes. A repeated name
/// (compared without case, FUN_100b08f0) loads into the first one.
pub fn parse_patterns(doc: &m2_sdl::Document) -> Vec<Pattern> {
    let mut out: Vec<Pattern> = Vec::new();
    for n in doc.nodes() {
        let i = match out.iter().position(|p| p.name.eq_ignore_ascii_case(&n.name)) {
            Some(i) => i,
            None => {
                out.push(Pattern { name: n.name.clone(), models: Vec::new(), density: 1.0 });
                out.len() - 1
            }
        };
        if let Some(m) = n.child("models") {
            out[i].models = m.children().map(|c| c.name.to_ascii_lowercase()).collect();
        }
        if let Some(d) = n.child("dencity").and_then(|d| d.value(0)).and_then(Value::as_f64) {
            out[i].density = d as f32;
        }
    }
    out
}

/// Set pattern of each `.grass` pattern slot. `PMAP` names match exactly,
/// case included (FUN_100ac080); without a `PMAP` the slots are the set's
/// own indices. Unmatched slots are `None` and their cells are cleared.
pub fn pattern_slots(grass: &Grass, patterns: &[Pattern]) -> Vec<Option<usize>> {
    if grass.patterns.is_empty() {
        return (0..patterns.len()).map(Some).collect();
    }
    grass.patterns.iter().map(|name| patterns.iter().position(|p| p.name == *name)).collect()
}

/// The model a cell shows: its pattern through `slots`, and the variant
/// clamped to the pattern's model count.
pub fn cell_model<'a>(cell: GrassCell, slots: &[Option<usize>], patterns: &'a [Pattern]) -> Option<&'a str> {
    let p = &patterns[(*slots.get(cell.pattern() as usize)?)?];
    let v = (cell.variant() as usize).min(p.models.len().checked_sub(1)?);
    Some(&p.models[v])
}

/// Entity name -> resource path without extension, registered as
/// `xEntity::xRaw` (scene.dll 0x1000eed0) does: every `entity/**.def` by file
/// stem, then every `.mdl` whose stem has no `.def`. The model of an entity
/// is that path plus `.mdl` (`xRaw::Load` 0x1000e6e0).
#[derive(Debug, Clone, Default)]
pub struct ModelIndex {
    paths: HashMap<String, String>,
}

impl ModelIndex {
    pub fn new(vfs: &Vfs) -> Self {
        let names = vfs.names();
        let mut paths = HashMap::new();
        for ext in [".def", ".mdl"] {
            for n in names.iter().filter(|n| n.starts_with("entity/")) {
                if let Some(base) = n.strip_suffix(ext) {
                    let stem = base.rsplit('/').next().unwrap_or(base);
                    paths.entry(stem.to_owned()).or_insert_with(|| base.to_owned());
                }
            }
        }
        ModelIndex { paths }
    }

    pub fn path(&self, name: &str) -> Option<&str> {
        self.paths.get(&name.to_ascii_lowercase()).map(String::as_str)
    }
}

/// A pattern model baked into model space as FUN_100affd0 does.
#[derive(Debug, Clone, Default)]
pub struct GrassModel {
    /// Diffuse texture of the first view's first submesh material (VFS `.dds`).
    pub texture: Option<String>,
    /// Bone matrices applied (the `.mdl` root's y mirror included); colour
    /// from the mesh or white; `uv` as stored (see [`GrassBatch`]); `uv1.x`
    /// is the sway weight `z / bounds.max.z`. Normals are set per cell.
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Box of the views' mesh boxes through their bone matrices
    /// (`xBone::GetBoundingBox` 0x1001a420).
    pub bounds: [[f32; 3]; 2],
}

impl GrassModel {
    /// Load and bake the model of entity `name`.
    pub fn load(vfs: &Vfs, index: &ModelIndex, name: &str) -> Result<GrassModel> {
        let base = index.path(name).ok_or_else(|| anyhow!("no entity {name}"))?;
        let dir = base.rsplit_once('/').map_or("", |p| p.0);
        let mdl = format!("{base}.mdl");
        let doc = m2_sdl::parse(&vfs.read(&mdl).with_context(|| mdl.clone())?).map_err(|e| anyhow!("{mdl}: {e}"))?;
        let mesh = format!("{dir}/.mesh");
        let file = m2_mesh::parse(&vfs.read(&mesh).with_context(|| mesh.clone())?).with_context(|| mesh.clone())?;
        Ok(GrassModel::bake(vfs, dir, &Skeleton::parse(&doc), &file))
    }

    /// Every view of every bone in pre-order (FUN_100b0a10), each mesh's
    /// whole vertex and index buffer through its bone's model-space matrix.
    pub fn bake(vfs: &Vfs, dir: &str, skeleton: &Skeleton, file: &MeshFile) -> GrassModel {
        let world = skeleton.world();
        let views: Vec<_> = skeleton
            .bones
            .iter()
            .zip(&world)
            .flat_map(|(b, m)| b.views.iter().map(move |(v, _)| (v, m)))
            .filter_map(|(v, m)| file.meshes.iter().find(|x| x.name.eq_ignore_ascii_case(v)).map(|x| (x, m)))
            .collect();
        let mut out = GrassModel::default();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (mesh, m) in &views {
            let b = mesh.bounds;
            for k in 0..8 {
                let c = [b[if k & 1 == 0 { 0 } else { 3 }], b[if k & 2 == 0 { 1 } else { 4 }], b[if k & 4 == 0 { 2 } else { 5 }]];
                let p = m.transform(c);
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
        }
        if views.is_empty() {
            return out;
        }
        out.bounds = [lo, hi];
        let top = hi[2];
        for (mesh, m) in &views {
            let Some(sm) = mesh.submeshes.first() else { continue };
            let l = VertexLayout::from_format(sm.format);
            let Some(po) = l.position else { continue };
            if out.texture.is_none() {
                out.texture = material_texture(vfs, dir, &sm.material);
            }
            let base = out.vertices.len() as u32;
            let n = mesh.vertex_count as usize;
            for i in 0..n {
                let src = mesh.floats::<3>(i, po);
                let color = match l.color0 {
                    // D3DCOLOR is BGRA in memory.
                    Some(o) => {
                        let c = &mesh.vertex(i)[o..o + 4];
                        [c[2], c[1], c[0], c[3]].map(|b| b as f32 / 255.0)
                    }
                    None => [1.0; 4],
                };
                let uv = if l.texcoords.1 > 0 { mesh.floats::<2>(i, l.texcoords.0) } else { [0.0; 2] };
                let sway = if top.abs() > 1e-6 { src[2] / top } else { 0.0 };
                out.vertices.push(Vertex {
                    pos: m.transform(src),
                    normal: [0.0, 0.0, 1.0],
                    uv,
                    uv1: [sway, 0.0],
                    color,
                    tangent: [1.0, 0.0, 0.0, 1.0],
                });
            }
            for t in mesh.indices.chunks_exact(3) {
                if t.iter().all(|&i| (i as usize) < n) {
                    out.indices.extend(t.iter().map(|&i| base + i));
                }
            }
        }
        out
    }
}

/// One cell's triangles inside a [`GrassBatch`], for the per-cell distance
/// cull and sort of Paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrassCellSpan {
    /// Cell centre on the land, the point Paint measures distance from.
    pub center: [f32; 3],
    pub first_index: u32,
    pub index_count: u32,
}

/// The cells of one 20 x 20 cluster that share a texture, in the game's
/// cell order (rows of increasing y, x increasing within a row).
///
/// Drawing as Paint does with `r_grassBlend 1` (the default): layer alpha,
/// BLEND with the alpha test > 0, no culling (`r_grassCull 0`), clusters
/// and then each cluster's cells back to front by squared distance from
/// the camera to `center`, cells only within [`GRASS_DISTANCE`] and with a
/// [`CELL_RADIUS`] sphere in the frustum. `uv1` is the wind input
/// `(sway weight, phase)`; normals are the land normal of the cell.
#[derive(Debug, Clone, PartialEq)]
pub struct GrassBatch {
    /// VFS path of the `.dds`. The game packs every grass texture into one
    /// atlas and remaps `uv` into it; drawing each texture alone needs no remap.
    pub texture: String,
    /// `r_grassBlend`: true draws in the alpha layer, sorted back to front;
    /// false would be alpha test in the entity layer, sorted front to back.
    pub alpha_blend: bool,
    /// Centre of the cluster box (cluster +0x1c), Paint's sort point; the
    /// same for every batch of a cluster.
    pub center: [f32; 3],
    /// Cluster box: each cell's model box moved to the cell, not rotated.
    pub bounds: [[f32; 3]; 2],
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub cells: Vec<GrassCellSpan>,
}

/// Grass of the map in `map_dir` (`{map_dir}/.grass`), one batch per
/// (cluster, texture); empty when the map has no grass file.
pub fn build_grass(vfs: &Vfs, map_dir: &str, heightmap: &Heightmap) -> Result<Vec<GrassBatch>> {
    let path = format!("{map_dir}/.grass");
    if !vfs.exists(&path) {
        return Ok(Vec::new());
    }
    let grass = m2_terrain::parse_grass(&vfs.read(&path)?).with_context(|| path.clone())?;
    let patterns = load_patterns(vfs)?;
    let slots = pattern_slots(&grass, &patterns);
    let used: HashSet<&str> = grass.cells.iter().filter(|c| c.has_grass()).filter_map(|&c| cell_model(c, &slots, &patterns)).collect();
    let index = ModelIndex::new(vfs);
    let mut models: HashMap<&str, GrassModel> = HashMap::new();
    for name in used {
        match GrassModel::load(vfs, &index, name) {
            Ok(m) if m.texture.is_some() && !m.vertices.is_empty() => {
                models.insert(name, m);
            }
            Ok(_) => eprintln!("grass model {name}: no geometry or texture"),
            Err(e) => eprintln!("grass model {name}: {e:#}"),
        }
    }
    let unmatched = grass.cells.iter().filter(|c| c.has_grass() && cell_model(**c, &slots, &patterns).is_none()).count();
    if unmatched > 0 {
        eprintln!("{path}: {unmatched} cells with an unknown grass pattern");
    }
    Ok(place_grass(&grass, heightmap, |c| cell_model(c, &slots, &patterns).and_then(|n| models.get(n))))
}

/// Lay out every present cell whose `model` is known, cluster by cluster
/// (rows of clusters, then the cells of each in rows).
pub fn place_grass<'a>(grass: &Grass, heightmap: &Heightmap, model: impl Fn(GrassCell) -> Option<&'a GrassModel>) -> Vec<GrassBatch> {
    let mut out = Vec::new();
    let [x0, y0, x1, y1] = grass.rect;
    if x1 <= x0 || y1 <= y0 || grass.cells.len() < grass.width() * grass.height() {
        return out;
    }
    let cs = if grass.param > 0.0 { grass.param } else { 1.0 };
    let w = grass.width();
    let mut dropped = 0usize;
    for cy in y0.div_euclid(CLUSTER_CELLS)..=(y1 - 1).div_euclid(CLUSTER_CELLS) {
        for cx in x0.div_euclid(CLUSTER_CELLS)..=(x1 - 1).div_euclid(CLUSTER_CELLS) {
            let mut batches: Vec<GrassBatch> = Vec::new();
            let (mut nv, mut nt) = (0usize, 0usize);
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for y in (cy * CLUSTER_CELLS).max(y0)..(cy * CLUSTER_CELLS + CLUSTER_CELLS).min(y1) {
                for x in (cx * CLUSTER_CELLS).max(x0)..(cx * CLUSTER_CELLS + CLUSTER_CELLS).min(x1) {
                    let cell = grass.cells[(y - y0) as usize * w + (x - x0) as usize];
                    if !cell.has_grass() {
                        continue;
                    }
                    let Some(m) = model(cell) else { continue };
                    let Some(texture) = &m.texture else { continue };
                    if nv + m.vertices.len() >= CLUSTER_LIMIT || nt + m.indices.len() / 3 >= CLUSTER_LIMIT {
                        dropped += 1;
                        continue;
                    }
                    nv += m.vertices.len();
                    nt += m.indices.len() / 3;
                    let c = [(x as f32 + 0.5) * cs, (y as f32 + 0.5) * cs];
                    let z = heightmap.ground(c[0], c[1]);
                    let n = land_normal(heightmap, c[0], c[1]);
                    let basis = cell_basis(n, ((cell.0 >> 16) & 0xff) as f32 * ROTATION_STEP);
                    let phase = wind_phase(c);
                    let at = [c[0], c[1], z];
                    for a in 0..3 {
                        lo[a] = lo[a].min(m.bounds[0][a] + at[a]);
                        hi[a] = hi[a].max(m.bounds[1][a] + at[a]);
                    }
                    let i = match batches.iter().position(|b| b.texture == *texture) {
                        Some(i) => i,
                        None => {
                            batches.push(GrassBatch {
                                texture: texture.clone(),
                                alpha_blend: true,
                                center: [0.0; 3],
                                bounds: [[0.0; 3]; 2],
                                vertices: Vec::new(),
                                indices: Vec::new(),
                                cells: Vec::new(),
                            });
                            batches.len() - 1
                        }
                    };
                    let b = &mut batches[i];
                    let base = b.vertices.len() as u32;
                    b.vertices.extend(m.vertices.iter().map(|v| {
                        let p = v.pos;
                        let r = |k: usize| p[0] * basis[0][k] + p[1] * basis[1][k] + p[2] * basis[2][k] + at[k];
                        Vertex { pos: [r(0), r(1), r(2)], normal: n, uv1: [v.uv1[0], phase], ..*v }
                    }));
                    b.cells.push(GrassCellSpan { center: at, first_index: b.indices.len() as u32, index_count: m.indices.len() as u32 });
                    b.indices.extend(m.indices.iter().map(|&i| base + i));
                }
            }
            let center = [0, 1, 2].map(|a| (lo[a] + hi[a]) * 0.5);
            for mut b in batches {
                b.center = center;
                b.bounds = [lo, hi];
                out.push(b);
            }
        }
    }
    if dropped > 0 {
        eprintln!("grass: {dropped} cells dropped: too many polygons in grass cluster");
    }
    out
}

/// Land normal from four heightmap samples half a spacing away
/// (`eHeightmap::Normal` 0x100b4090), (0, 0, 1) when degenerate.
pub fn land_normal(h: &Heightmap, x: f32, y: f32) -> [f32; 3] {
    let sp = h.spacing();
    let s = sp * 0.5;
    let n = [h.ground(x - s, y) - h.ground(x + s, y), h.ground(x, y - s) - h.ground(x, y + s), sp];
    let l = dot(n, n);
    if l > 1e-12 {
        n.map(|v| v / l.sqrt())
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Wind phase of a cell centre: sin(0.01 |(500, 500) - c|).
pub fn wind_phase(c: [f32; 2]) -> f32 {
    let (dx, dy) = (WIND_CENTER[0] - c[0], WIND_CENTER[1] - c[1]);
    (0.01 * (dx * dx + dy * dy).sqrt()).sin()
}

/// Rows X', Y', Z' of a cell's model matrix (FUN_10004da0): Z' is the land
/// normal, X' the heading `theta` made perpendicular to it, Y' = Z' x X'.
pub fn cell_basis(n: [f32; 3], theta: f32) -> [[f32; 3]; 3] {
    // The heading is a unit vector at polar angle pi/2, computed in floats.
    let half_pi = std::f32::consts::FRAC_PI_2;
    let (s, c) = theta.sin_cos();
    let mut d = [c * half_pi.sin(), s * half_pi.sin(), half_pi.cos()];
    let k = cross(d, n);
    if dot(k, k) < 1e-5 {
        d = if n[0].abs() <= n[2].abs() { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    }
    let dn = dot(d, n);
    let x = [d[0] - n[0] * dn, d[1] - n[1] * dn, d[2] - n[2] * dn];
    let l = dot(x, x);
    let x = if l > 1e-12 { x.map(|v| v / l.sqrt()) } else { [0.0, 0.0, 1.0] };
    [x, cross(n, x), n]
}

/// Diffuse texture of material `name` in `dir/.material`; `../lib/name`
/// names a material of another folder's library.
fn material_texture(vfs: &Vfs, dir: &str, name: &str) -> Option<String> {
    let (lib, name) = match name.rsplit_once('/') {
        Some((rel, n)) => (join(dir, rel), n),
        None => (dir.to_owned(), name),
    };
    let doc = m2_sdl::parse(&vfs.read(&format!("{lib}/.material")).ok()?).ok()?;
    let node = doc.nodes().find(|n| n.value(0).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case(name)))?;
    let diffuse = node.child("diffuse")?.value(0)?.as_str()?;
    Some(texture_path(diffuse, &lib))
}

/// A material texture name as a `.dds` resource: `$/x` is in
/// `texture/common/`, `/x` is absolute, anything else is relative to `dir`
/// (as `material::texture_path`).
pub(crate) fn texture_path(path: &str, dir: &str) -> String {
    let base = if let Some(rest) = path.strip_prefix("$/") {
        format!("texture/common/{rest}")
    } else if let Some(abs) = path.strip_prefix('/') {
        abs.to_owned()
    } else if dir.is_empty() {
        path.to_owned()
    } else {
        format!("{dir}/{path}")
    };
    let n = m2_vfs::normalize(&base);
    if n.ends_with(".dds") {
        n
    } else {
        format!("{n}.dds")
    }
}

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

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_terrain::Cell;

    fn flat(height_cm: i16) -> Heightmap {
        Heightmap {
            version: 2,
            cell_size_cm: 100,
            width: 64,
            height: 64,
            params: [32.0, 32.0],
            passability: Vec::new(),
            layer2: Vec::new(),
            cells: vec![Cell { height: height_cm, pass: 0, layer2: 0 }; 64 * 64],
        }
    }

    /// One triangle 1 m tall in model space.
    fn blade() -> GrassModel {
        let v = |p: [f32; 3]| Vertex { pos: p, uv1: [p[2], 0.0], color: [1.0; 4], tangent: [1.0, 0.0, 0.0, 1.0], ..Default::default() };
        GrassModel {
            texture: Some("t.dds".into()),
            vertices: vec![v([0.0, 0.0, 0.0]), v([1.0, 0.0, 0.0]), v([0.0, 0.0, 1.0])],
            indices: vec![0, 1, 2],
            bounds: [[0.0; 3], [1.0, 0.0, 1.0]],
        }
    }

    fn grid(rect: [i32; 4], cell: impl Fn(i32, i32) -> u32) -> Grass {
        let mut cells = Vec::new();
        for y in rect[1]..rect[3] {
            for x in rect[0]..rect[2] {
                cells.push(GrassCell(cell(x, y)));
            }
        }
        Grass { patterns: Vec::new(), rect, param: 1.0, cells }
    }

    #[test]
    fn basis_stands_on_the_normal() {
        let n = {
            let v = [0.3f32, -0.2, 1.0];
            let l = dot(v, v).sqrt();
            v.map(|c| c / l)
        };
        for theta in [0.0f32, 1.0, 2.5, 5.9] {
            let [x, y, z] = cell_basis(n, theta);
            assert_eq!(z, n);
            assert!(dot(x, x).sqrt() - 1.0 < 1e-5 && dot(x, n).abs() < 1e-5 && dot(y, n).abs() < 1e-5);
            assert!((dot(cross(x, y), z) - 1.0).abs() < 1e-5);
        }
        // Flat ground: X' is the heading itself.
        let [x, y, _] = cell_basis([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2);
        assert!(x[0].abs() < 1e-6 && (x[1] - 1.0).abs() < 1e-6 && (y[0] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn cells_sit_on_the_land() {
        let hm = flat(250);
        // One cell at (3, -2), rotation byte 64 (a quarter turn less a bit).
        let g = grid([0, -4, 8, 4], |x, y| if (x, y) == (3, -2) { 1 << 27 | 64 << 16 } else { 0 });
        let m = blade();
        let out = place_grass(&g, &hm, |_| Some(&m));
        assert_eq!(out.len(), 1);
        let b = &out[0];
        assert_eq!((b.vertices.len(), b.indices.clone()), (3, vec![0, 1, 2]));
        assert_eq!(b.cells, vec![GrassCellSpan { center: [3.5, -1.5, 2.5], first_index: 0, index_count: 3 }]);
        let theta = 64.0 * ROTATION_STEP;
        let p = b.vertices[1].pos;
        assert!((p[0] - (3.5 + theta.cos())).abs() < 1e-5 && (p[1] - (-1.5 + theta.sin())).abs() < 1e-5 && (p[2] - 2.5).abs() < 1e-5);
        assert_eq!(b.vertices[2].pos, [3.5, -1.5, 3.5]);
        assert_eq!(b.vertices[0].normal, [0.0, 0.0, 1.0]);
        assert_eq!(b.vertices[2].uv1, [1.0, wind_phase([3.5, -1.5])]);
        assert_eq!(b.center, [3.5 + 0.5, -1.5, 3.0]);
    }

    #[test]
    fn clusters_are_20_cells() {
        let hm = flat(0);
        let g = grid([-25, -1, 25, 1], |_, _| 1 << 27);
        let m = blade();
        let out = place_grass(&g, &hm, |_| Some(&m));
        // x clusters -2 (cells -25..-20), -1, 0, 1 (cells 20..25); y clusters -1 and 0.
        assert_eq!(out.len(), 8);
        assert_eq!(out[0].cells.len(), 5);
        assert_eq!(out[1].cells.len(), 20);
        assert_eq!(out[0].cells[0].center[..2], [-24.5, -0.5]);
        assert_eq!(out.iter().map(|b| b.cells.len()).sum::<usize>(), 100);
    }

    #[test]
    fn slope_normal() {
        let mut hm = flat(0);
        for y in 0..64 {
            for x in 0..64 {
                hm.cells[y * 64 + x].height = (x * 10) as i16; // 0.1 m per metre in x
            }
        }
        let n = land_normal(&hm, 0.3, 0.7);
        let e = [-0.1f32, 0.0, 1.0];
        let l = dot(e, e).sqrt();
        assert!((0..3).all(|k| (n[k] - e[k] / l).abs() < 1e-5), "{n:?}");
    }

    fn install() -> Option<Vfs> {
        let found = std::env::current_dir().ok().and_then(|d| Vfs::find_install(&d).ok()).or_else(|| {
            [
                r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
                r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
                r"C:\GOG Games\Majesty 2 Collection",
            ]
            .iter()
            .map(std::path::PathBuf::from)
            .find(|p| p.join("Majesty2.exe").is_file())
        });
        let Some(game) = found else {
            eprintln!("skipped: no Majesty 2 install");
            return None;
        };
        match Vfs::mount_install(&game, m2_vfs::Edition::Base) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("skipped: {e}");
                None
            }
        }
    }

    #[test]
    fn shipped_patterns() {
        let Some(vfs) = install() else { return };
        let p = load_patterns(&vfs).unwrap();
        assert_eq!(p.len(), 14);
        assert_eq!(p[4].name, "grass_green_Big");
        assert_eq!(p[4].models, ["grass_green_04", "grass_green_05", "grass_green_04"]);
        assert_eq!(p[3].models, ["grass_green_02", "grass_green_03"]);
        let index = ModelIndex::new(&vfs);
        let m = GrassModel::load(&vfs, &index, "grass_green_04").unwrap();
        assert_eq!(m.texture.as_deref(), Some("texture/common/flora/grass/grass_green_04.dds"));
        assert!((m.bounds[1][2] - 1.8015).abs() < 1e-3, "{:?}", m.bounds);
        assert!(m.vertices.iter().all(|v| v.uv1[0] <= 1.0 + 1e-5));
        // The y mirror of the .mdl root bone is applied.
        let file = m2_mesh::parse(&vfs.read("entity/landscape/grass/grass_green_04/.mesh").unwrap()).unwrap();
        let raw = file.meshes[0].floats::<3>(0, 0);
        assert_eq!(m.vertices[0].pos, [raw[0], -raw[1], raw[2]]);
        assert_eq!(m.bounds[0][1], -file.meshes[0].bounds[4]);
        // grass_02 has a definition but its folder holds grass_01.mdl only.
        assert!(GrassModel::load(&vfs, &index, "grass_02").is_err());
    }

    #[test]
    fn mp_01_grass() {
        let Some(vfs) = install() else { return };
        let dir = "map/multiplayer_missions/mp_01";
        let hm = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap")).unwrap()).unwrap();
        let out = build_grass(&vfs, dir, &hm).unwrap();
        let cells: usize = out.iter().map(|b| b.cells.len()).sum();
        assert_eq!(cells, 16704);
        let mut per_texture: HashMap<&str, usize> = HashMap::new();
        for b in &out {
            *per_texture.entry(b.texture.as_str()).or_default() += b.cells.len();
            assert!(b.alpha_blend && !b.indices.is_empty() && b.indices.len() % 3 == 0);
            assert!(b.indices.iter().all(|&i| (i as usize) < b.vertices.len()));
            assert!((0..3).all(|a| b.bounds[0][a] <= b.center[a] && b.center[a] <= b.bounds[1][a]));
            for c in &b.cells {
                assert!((c.center[2] - hm.ground(c.center[0], c.center[1])).abs() < 1e-6);
                assert!(c.first_index + c.index_count <= b.indices.len() as u32);
            }
            for v in &b.vertices {
                assert!(v.pos.iter().chain(&v.normal).chain(&v.uv).chain(&v.uv1).all(|f| f.is_finite()));
                assert!((0..3).all(|a| v.pos[a] >= b.bounds[0][a] - 2.0 && v.pos[a] <= b.bounds[1][a] + 2.0));
            }
        }
        let mut t: Vec<_> = per_texture.into_iter().collect();
        t.sort();
        eprintln!("{} batches; cells per texture {t:?}", out.len());
        // grass_green_Big: models 04, 05, 04 -> green_04 4824 + 4888, green_05 (texture green_02) 4879;
        // grass_green_03: green_02 547, green_03 523; swamp 30; forest 01 333 + 323, 02 357.
        let get = |n: &str| t.iter().find(|(k, _)| k.ends_with(n)).map_or(0, |e| e.1);
        assert_eq!(get("grass_green_04.dds"), 4824 + 4888);
        assert_eq!(get("grass_green_02.dds"), 4879 + 547);
        assert_eq!(get("grass_green_03.dds"), 523);
        assert_eq!(get("grass_swamp_02.dds"), 30);
        assert_eq!(get("grass_forest_01.dds"), 333 + 323);
        assert_eq!(get("grass_forest_02.dds"), 357);
    }

    /// Every map's grass resolves to models (grass_02 is known to be broken).
    #[test]
    fn all_maps_grass() {
        let Some(vfs) = install() else { return };
        let patterns = load_patterns(&vfs).unwrap();
        let index = ModelIndex::new(&vfs);
        let mut broken = HashMap::<String, usize>::new();
        let mut loads = HashMap::<String, bool>::new();
        let mut maps = 0;
        for name in vfs.names().into_iter().filter(|n| n.starts_with("map/") && n.ends_with("/.grass")) {
            let Ok(g) = m2_terrain::parse_grass(&vfs.read(name).unwrap()) else { continue };
            maps += 1;
            let slots = pattern_slots(&g, &patterns);
            let used: HashSet<&str> = g.cells.iter().filter(|c| c.has_grass()).filter_map(|&c| cell_model(c, &slots, &patterns)).collect();
            for m in used {
                let ok = *loads
                    .entry(m.to_owned())
                    .or_insert_with(|| GrassModel::load(&vfs, &index, m).is_ok_and(|m| !m.vertices.is_empty() && m.texture.is_some()));
                if !ok {
                    *broken.entry(m.to_owned()).or_default() += 1;
                }
            }
        }
        eprintln!("{maps} grass maps; maps using a model that does not load: {broken:?}");
        assert!(maps > 0);
        assert!(broken.keys().all(|k| k == "grass_02"), "{broken:?}");
    }
}
