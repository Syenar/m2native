//! Turn game resources into plain geometry and textures for the renderer.

use anyhow::{bail, Context, Result};
use glam::Vec3;
use m2_mesh::{Mesh, VertexLayout};
use m2_vfs::Vfs;
use m2_world::{Instances, Matrix34, Skeleton};
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub enum TexFormat {
    Rgba8,
    Bc1,
    Bc2,
    Bc3,
}

pub struct TextureData {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: TexFormat,
    pub mips: Vec<Vec<u8>>,
}

pub struct Draw {
    pub first_index: u32,
    pub index_count: u32,
    pub texture: usize,
    /// Second layer of a `blend` material, mixed in by vertex alpha
    /// (provisional: the blend shader is not traced yet).
    pub texture1: Option<usize>,
    pub alpha_test: bool,
}

#[derive(Default)]
pub struct SceneData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
    /// Index 0 is a 1x1 white texture.
    pub textures: Vec<TextureData>,
    pub min: Vec3,
    pub max: Vec3,
    pub title: String,
    /// Set for a single model: its skeleton, to pose and animate.
    pub skin: Option<Skin>,
}

/// One vertex's bind-pose position and normal (model space) and up to three
/// bone influences.
struct SkinVert {
    pos: [f32; 3],
    normal: [f32; 3],
    bones: [u16; 3],
    weights: [f32; 3],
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

impl Skin {
    pub fn frame_count(&self) -> u32 {
        self.clip.as_ref().map_or(0, |c| c.0.frame_count)
    }

    /// Pose the model at `frame` of its clip and write the vertices.
    pub fn pose(&self, frame: f32, out: &mut [Vertex]) {
        let mut locals: Vec<Matrix34> = self.skeleton.bones.iter().map(|b| b.local).collect();
        if let Some((clip, track)) = &self.clip {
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
        let world = self.skeleton.world_with(&locals);
        let m: Vec<Matrix34> = self.inv_bind.iter().zip(&world).map(|(i, w)| i.then(w)).collect();
        for (v, o) in self.verts.iter().zip(out.iter_mut()) {
            let (mut p, mut n) = ([0f32; 3], [0f32; 3]);
            for k in 0..3 {
                let w = v.weights[k];
                if w == 0.0 {
                    continue;
                }
                let b = &m[v.bones[k] as usize];
                let (tp, tn) = (b.transform(v.pos), b.rotate(v.normal));
                for c in 0..3 {
                    p[c] += tp[c] * w;
                    n[c] += tn[c] * w;
                }
            }
            o.pos = p;
            o.normal = Vec3::from(n).normalize_or_zero().into();
        }
    }
}

impl SceneData {
    fn new(title: String) -> Self {
        SceneData {
            textures: vec![TextureData {
                name: "white".into(),
                width: 1,
                height: 1,
                format: TexFormat::Rgba8,
                mips: vec![vec![255; 4]],
            }],
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
            title,
            ..Default::default()
        }
    }

    fn grow(&mut self, p: [f32; 3]) {
        self.min = self.min.min(p.into());
        self.max = self.max.max(p.into());
    }
}

/// Load what `name` points at: a `.mesh` file, a folder holding one, or a map
/// folder (with `.heightmap`).
pub fn load(vfs: &Vfs, name: &str, anim: Option<&str>) -> Result<SceneData> {
    let n = m2_vfs::normalize(name);
    let n = n.trim_end_matches('/');
    let dir = if n.ends_with(".mesh") { n.rsplit_once('/').map_or("", |p| p.0).to_owned() } else { n.to_owned() };
    let hm = format!("{dir}/.heightmap");
    if vfs.exists(&hm) {
        return load_map(vfs, &dir);
    }
    if !n.ends_with(".mesh") {
        if let Some(model) = load_model(vfs, &dir) {
            return load_unit(vfs, model, anim);
        }
    }
    let mesh = if n.ends_with(".mesh") { n.to_owned() } else { format!("{dir}/.mesh") };
    if !vfs.exists(&mesh) {
        bail!("no .mesh or .heightmap at {name}");
    }
    let mut s = SceneData::new(mesh.clone());
    let file = m2_mesh::parse(&vfs.read(&mesh)?).with_context(|| mesh.clone())?;
    let m = file.meshes.first().context("empty mesh file")?;
    let mats = Materials::load(vfs, &dir);
    add_mesh(vfs, &mut s, m, &mats, &dir);
    Ok(s)
}

fn load_map(vfs: &Vfs, dir: &str) -> Result<SceneData> {
    let mut s = SceneData::new(dir.to_owned());
    let mesh = format!("{dir}/.mesh");
    if !vfs.exists(&mesh) {
        // No baked land mesh: show the heightmap grid instead.
        let h = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap"))?)?;
        add_terrain(&mut s, &h);
    } else {
        let file = m2_mesh::parse(&vfs.read(&mesh)?)?;
        let mats = Materials::load(vfs, dir);
        // The land mesh is stored mirrored in y, like every exported model
        // (their .mdl roots carry the same orientation).
        let mirror = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };
        for m in &file.meshes {
            add_mesh_at(vfs, &mut s, m, &mats, dir, &mirror);
        }
    }
    let hm = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap"))?)?;
    let land = |x: f32, y: f32| hm.ground(x, y);
    let (lmin, lmax) = (s.min, s.max);
    let mut placed = 0;
    let mut missing: HashMap<String, usize> = HashMap::new();
    let defs = def_index(vfs);
    let mut models: HashMap<String, Option<Model>> = HashMap::new();
    let mut files = vec![format!("{dir}/map")];
    let mission = dir.rsplit('/').next().unwrap_or("");
    files.push(format!("{dir}/{mission}.mi"));
    let mut all = Instances::default();
    for f in files.iter().filter(|f| vfs.exists(f)) {
        let doc = m2_sdl::parse(&vfs.read(f)?).map_err(|e| anyhow::anyhow!("{f}: {e:?}"))?;
        let inst = Instances::parse(&doc);
        all.entities.extend(inst.entities);
        all.links.extend(inst.links);
        all.pieces.extend(inst.pieces);
    }
    // World matrix of every entity, resolving links to bones of their parents.
    let by_id: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| e.id.map(|id| (id, i))).collect();
    let link_of: HashMap<i64, &m2_world::Link> = all.links.iter().map(|l| (l.child, l)).collect();
    let mut world: Vec<Option<Matrix34>> = vec![None; all.entities.len()];
    for i in 0..all.entities.len() {
        resolve(i, &all, &by_id, &link_of, &land, &defs, vfs, &mut models, &mut world, 0);
    }
    // Building pieces: show built ones, and the `dummy_static_N` level piece
    // matching the owner's current upgrade (provisional: the building logic
    // that switches pieces is not traced yet).
    let hidden: std::collections::HashSet<i64> = all
        .pieces
        .iter()
        .filter(|p| {
            let level = p.owner.and_then(|o| by_id.get(&o)).and_then(|&i| all.entities[i].upgrade).unwrap_or(1);
            match p.place.strip_prefix("dummy_static_").and_then(|n| n.parse::<i64>().ok()) {
                Some(n) => n != level,
                None => !p.built,
            }
        })
        .map(|p| p.id)
        .collect();
    for (i, e) in all.entities.iter().enumerate() {
        let Some(w) = world[i] else { continue };
        if e.id.is_some_and(|id| hidden.contains(&id)) {
            continue;
        }
        let key = e.def.to_ascii_lowercase();
        let Some(Some(model)) = models.get(&key) else {
            *missing.entry(key).or_default() += 1;
            continue;
        };
        let bw = model.skeleton.world();
        let mut drew = false;
        for (b, bone) in model.skeleton.bones.iter().enumerate() {
            for (mesh, lod) in &bone.views {
                if *lod != 0 {
                    continue;
                }
                if let Some(m) = model.file.meshes.iter().find(|m| m.name.eq_ignore_ascii_case(mesh)) {
                    add_mesh_at(vfs, &mut s, m, &model.mats, &model.dir, &bw[b].then(&w));
                    drew = true;
                }
            }
        }
        placed += drew as usize;
    }
    s.min = lmin;
    s.max = lmax;
    let mut miss: Vec<_> = missing.into_iter().collect();
    miss.sort_by(|a, b| b.1.cmp(&a.1));
    eprintln!("{} entities, {placed} drawn; without a model: {:?}", all.entities.len(), &miss[..miss.len().min(12)]);
    Ok(s)
}

/// A model with its skeleton, posed and optionally animated with `anim`
/// (a clip name from the folder, like `idle`).
fn load_unit(vfs: &Vfs, model: Model, anim: Option<&str>) -> Result<SceneData> {
    let mut s = SceneData::new(format!("{}/{}.mdl", model.dir, model.dir.rsplit('/').next().unwrap_or("")));
    let sk = &model.skeleton;
    let bind = sk.world();
    let mut verts = Vec::new();
    for (b, bone) in sk.bones.iter().enumerate() {
        for (mesh, lod) in &bone.views {
            let Some(m) = model.file.meshes.iter().find(|m| m.name.eq_ignore_ascii_case(mesh)).filter(|_| *lod == 0) else { continue };
            let start = s.vertices.len();
            add_mesh_at(vfs, &mut s, m, &model.mats, &model.dir, &bind[b]);
            let inf = influences(m, sk, b);
            for (v, (bones, weights)) in s.vertices[start..].iter().zip(inf) {
                verts.push(SkinVert { pos: v.pos, normal: v.normal, bones, weights });
            }
        }
    }
    if verts.len() != s.vertices.len() {
        bail!("skin vertex count mismatch");
    }
    let (clip, fps) = match anim {
        Some(a) => {
            let path = format!("{}/{a}.anm", model.dir);
            let clip = m2_anim::Clip::new(&m2_anim::parse(&vfs.read(&path)?).with_context(|| path.clone())?);
            let track = sk.bones.iter().map(|b| clip.bones.iter().position(|n| n.eq_ignore_ascii_case(&b.name))).collect();
            (Some((clip, track)), 30.0 * clip_speed(vfs, &model.dir, a))
        }
        None => (None, 30.0),
    };
    s.skin = Some(Skin { inv_bind: bind.iter().map(|m| m.inverse()).collect(), skeleton: model.skeleton, verts, clip, fps });
    Ok(s)
}

/// The clip's `{binary "NAME" {speed S}}` from the folder's `anim.inc`
/// (1 when absent). The base rate it scales is provisional (30 frames/s).
fn clip_speed(vfs: &Vfs, dir: &str, name: &str) -> f32 {
    let Ok(doc) = vfs.read(&format!("{dir}/anim.inc")).map_err(|_| ()).and_then(|d| m2_sdl::parse(&d).map_err(|_| ())) else { return 1.0 };
    fn find(n: &m2_sdl::Node, name: &str) -> Option<f32> {
        if n.name.eq_ignore_ascii_case("binary") && n.value(0).and_then(|v| v.as_str()).is_some_and(|v| v.eq_ignore_ascii_case(name)) {
            return n.children().find(|c| c.name.eq_ignore_ascii_case("speed")).and_then(|c| c.value(0)).and_then(|v| v.as_f64()).map(|v| v as f32);
        }
        n.children().find_map(|c| find(c, name))
    }
    let speed = doc.nodes().find_map(|n| find(n, name)).unwrap_or(1.0);
    speed
}

/// Bone influences of each vertex `add_mesh_at` copies from `m`, in the same
/// order. Index bytes go through the submesh palette to a skin slot: slot 0
/// is `view` (the bone showing the mesh), slot k is `SKIN` name k-1. The last
/// weight is implied (1 - the stored ones).
fn influences(m: &Mesh, sk: &Skeleton, view: usize) -> Vec<([u16; 3], [f32; 3])> {
    let slots: Vec<usize> = std::iter::once(view).chain(m.bones.iter().map(|n| sk.find(n).unwrap_or(view))).collect();
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for sm in &m.submeshes {
        let key = (sm.first_vertex, sm.vertex_count, sm.format);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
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
                weights[k] = if k < wn { f32::from_le_bytes(raw[wo + 4 * k..wo + 4 * k + 4].try_into().unwrap()) } else { rest };
                rest -= weights[k];
            }
            out.push((bones, weights));
        }
    }
    out
}

/// A model: its skeleton and the meshes its bones show.
struct Model {
    dir: String,
    skeleton: Skeleton,
    file: m2_mesh::MeshFile,
    mats: Materials,
}

/// Definition name -> folder, from every `entity/.../NAME/NAME.def`.
fn def_index(vfs: &Vfs) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for n in vfs.names() {
        if let Some(stem) = n.strip_suffix(".def") {
            if let Some((dir, name)) = stem.rsplit_once('/') {
                if dir.rsplit('/').next() == Some(name) {
                    out.entry(name.to_owned()).or_insert_with(|| dir.to_owned());
                }
            }
        }
    }
    out
}

fn load_model(vfs: &Vfs, dir: &str) -> Option<Model> {
    let name = dir.rsplit('/').next()?;
    let mdl = vfs.read(&format!("{dir}/{name}.mdl")).ok()?;
    let skeleton = Skeleton::parse(&m2_sdl::parse(&mdl).ok()?);
    let file = vfs.read(&format!("{dir}/.mesh")).ok().and_then(|d| m2_mesh::parse(&d).ok()).unwrap_or(m2_mesh::MeshFile { meshes: vec![] });
    Some(Model { dir: dir.to_owned(), skeleton, mats: Materials::load(vfs, dir), file })
}

#[allow(clippy::too_many_arguments)]
fn resolve(
    i: usize,
    all: &Instances,
    by_id: &HashMap<i64, usize>,
    link_of: &HashMap<i64, &m2_world::Link>,
    land: &dyn Fn(f32, f32) -> f32,
    defs: &HashMap<String, String>,
    vfs: &Vfs,
    models: &mut HashMap<String, Option<Model>>,
    world: &mut Vec<Option<Matrix34>>,
    depth: u32,
) -> Option<Matrix34> {
    if let Some(w) = world[i] {
        return Some(w);
    }
    let e = &all.entities[i];
    let key = e.def.to_ascii_lowercase();
    if !models.contains_key(&key) {
        let m = defs.get(&key).and_then(|d| load_model(vfs, d));
        models.insert(key.clone(), m);
    }
    let link = e.id.and_then(|id| link_of.get(&id));
    let w = match (link, e.xy) {
        (Some(l), _) if depth < 16 => {
            let p = *by_id.get(&l.parent)?;
            let pw = resolve(p, all, by_id, link_of, land, defs, vfs, models, world, depth + 1)?;
            let pkey = all.entities[p].def.to_ascii_lowercase();
            let bone = models.get(&pkey).and_then(|m| m.as_ref()).and_then(|m| {
                let b = m.skeleton.find(&l.bone)?;
                Some(m.skeleton.world()[b])
            });
            let local = e.matrix(0.0);
            local.then(&bone.unwrap_or(Matrix34::IDENTITY).then(&pw))
        }
        (_, Some([x, y])) => e.matrix(land(x, y)),
        _ => return None,
    };
    world[i] = Some(w);
    Some(w)
}

/// Terrain as a grid, coloured by passability class. One vertex per sample;
/// x grows with the column, y with the row, z is height.
fn add_terrain(s: &mut SceneData, h: &m2_terrain::Heightmap) {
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
    let base = s.vertices.len() as u32;
    for y in 0..ht {
        for x in 0..w {
            let z = h.height_m(x, y);
            let zx = h.height_m((x + 1).min(w - 1), y) - h.height_m(x.saturating_sub(1), y);
            let zy = h.height_m(x, (y + 1).min(ht - 1)) - h.height_m(x, y.saturating_sub(1));
            let n = Vec3::new(-zx, -zy, 2.0 * sp).normalize();
            let p = [x as f32 * sp, y as f32 * sp, z];
            s.grow(p);
            s.vertices.push(Vertex {
                pos: p,
                normal: n.into(),
                uv: [x as f32 / w as f32, y as f32 / ht as f32],
                color: color_of(h.cell(x, y).pass),
            });
        }
    }
    let first = s.indices.len() as u32;
    for y in 0..ht.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            let i = base + (y * w + x) as u32;
            let (r, d) = (1, w as u32);
            s.indices.extend_from_slice(&[i, i + r, i + d + r, i, i + d + r, i + d]);
        }
    }
    s.draws.push(Draw { first_index: first, index_count: s.indices.len() as u32 - first, texture: 0, texture1: None, alpha_test: false });
}

#[derive(Clone)]
struct Material {
    name: String,
    diffuse: Option<String>,
    diffuse1: Option<String>,
    alpha_test: bool,
}

struct Materials(Vec<Material>);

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

impl Materials {
    /// The `.material` library next to a mesh: SDL nodes like
    /// `{bump "name" {diffuse "path"} {blend none|test|...}}`.
    fn load(vfs: &Vfs, dir: &str) -> Self {
        thread_local! {
            static CACHE: std::cell::RefCell<HashMap<String, std::rc::Rc<Vec<Material>>>> = Default::default();
        }
        if let Some(v) = CACHE.with(|c| c.borrow().get(dir).cloned()) {
            return Materials(v.as_ref().clone());
        }
        let m = Self::load_uncached(vfs, dir);
        CACHE.with(|c| c.borrow_mut().insert(dir.to_owned(), std::rc::Rc::new(m.0.clone())));
        m
    }

    fn load_uncached(vfs: &Vfs, dir: &str) -> Self {
        let mut v = Vec::new();
        let Ok(data) = vfs.read(&format!("{dir}/.material")) else { return Materials(v) };
        let Ok(doc) = m2_sdl::parse(&data) else { return Materials(v) };
        for node in doc.nodes() {
            let Some(name) = node.value(0).and_then(|v| v.as_str()) else { continue };
            let get = |k: &str| node.child(k).and_then(|d| d.value(0)).and_then(|v| v.as_str()).map(str::to_owned);
            let (mut diffuse, diffuse1) = (get("diffuse"), get("diffuse1"));
            if node.name.eq_ignore_ascii_case("water") {
                // Water has no diffuse; its surface texture is `simple`.
                diffuse = get("simple");
            }
            let blend = node.child("blend").and_then(|d| d.value(0)).and_then(|v| v.as_str()).unwrap_or("none");
            v.push(Material { name: name.to_owned(), diffuse, diffuse1, alpha_test: blend == "test" });
        }
        Materials(v)
    }

    fn get(&self, name: &str) -> Option<&Material> {
        self.0.iter().find(|m| m.name.eq_ignore_ascii_case(name))
    }
}

fn add_mesh(vfs: &Vfs, s: &mut SceneData, m: &Mesh, mats: &Materials, dir: &str) {
    add_mesh_at(vfs, s, m, mats, dir, &Matrix34::IDENTITY);
}

fn add_mesh_at(vfs: &Vfs, s: &mut SceneData, m: &Mesh, mats: &Materials, dir: &str, xf: &Matrix34) {
    // Map meshes (BM01) give every submesh the whole vertex buffer: copy each
    // distinct range once.
    let mut copied: Vec<((u32, u32, u16), u32)> = Vec::new();
    for sm in &m.submeshes {
        let l = VertexLayout::from_format(sm.format);
        let (lo, hi) = (sm.first_vertex as usize, (sm.first_vertex + sm.vertex_count) as usize);
        let key = (sm.first_vertex, sm.vertex_count, sm.format);
        let known = copied.iter().find(|(k, _)| *k == key).map(|e| e.1);
        let base = known.unwrap_or(s.vertices.len() as u32);
        if known.is_none() {
            copied.push((key, base));
        }
        for i in (lo..hi).filter(|_| known.is_none()) {
            let pos = xf.transform(l.position.map_or([0.0; 3], |o| m.floats::<3>(i, o)));
            let normal = Vec3::from(xf.rotate(l.normal.map_or([0.0, 0.0, 1.0], |o| m.floats::<3>(i, o)))).normalize_or_zero().into();
            let uv = if l.texcoords.1 > 0 { m.floats::<2>(i, l.texcoords.0) } else { [0.0; 2] };
            let color = match l.color0 {
                Some(o) => {
                    let c = &m.vertex(i)[o..o + 4];
                    // D3DCOLOR is BGRA in memory.
                    [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, c[3] as f32 / 255.0]
                }
                None => [1.0; 4],
            };
            s.grow(pos);
            s.vertices.push(Vertex { pos, normal, uv, color });
        }
        let first = s.indices.len() as u32;
        for t in m.triangles(sm) {
            for i in t {
                s.indices.push(base + i - lo as u32);
            }
        }
        let shared;
        let (mat, mdir) = match sm.material.rsplit_once('/') {
            // `../common/name`: a material in another folder's library.
            Some((rel, name)) => {
                let d = join(dir, rel);
                shared = Materials::load(vfs, &d);
                (shared.get(name), d)
            }
            None => (mats.get(&sm.material), dir.to_owned()),
        };
        let dir = mdir.as_str();
        if mat.is_none() && std::env::var_os("M2VIEW_DEBUG").is_some() {
            eprintln!("no material {:?} in {dir}", sm.material);
        }
        let texture = mat.and_then(|m| m.diffuse.as_deref()).map_or(0, |d| texture_index(vfs, s, d, dir));
        let texture1 = mat.and_then(|m| m.diffuse1.as_deref()).map(|d| texture_index(vfs, s, d, dir));
        s.draws.push(Draw {
            first_index: first,
            index_count: s.indices.len() as u32 - first,
            texture,
            texture1,
            alpha_test: mat.is_some_and(|m| m.alpha_test),
        });
    }
}

/// Resolve a material texture path (absolute from the root, or relative to
/// the material's folder, without extension) and load it once.
fn texture_index(vfs: &Vfs, s: &mut SceneData, path: &str, dir: &str) -> usize {
    // `$` is the default bitmap path xRender::eTexture::Load pushes (render.dll 0x100322b0).
    let base = if let Some(rest) = path.strip_prefix("$/") {
        format!("texture/common/{rest}")
    } else if path.starts_with('/') {
        path.trim_start_matches('/').to_owned()
    } else {
        format!("{dir}/{path}")
    };
    let name = m2_vfs::normalize(&format!("{base}.dds"));
    if let Some(i) = s.textures.iter().position(|t| t.name == name) {
        return i;
    }
    match vfs.read(&name).map_err(anyhow::Error::from).and_then(|d| decode_dds(&name, &d)) {
        Ok(t) => {
            s.textures.push(t);
            s.textures.len() - 1
        }
        Err(e) => {
            eprintln!("texture {name}: {e:#}");
            0
        }
    }
}

pub fn decode_dds(name: &str, data: &[u8]) -> Result<TextureData> {
    use ddsfile::{D3DFormat, Dds};
    let dds = Dds::read(data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let (w, h) = (dds.get_width(), dds.get_height());
    let mips = dds.get_num_mipmap_levels().max(1);
    let d3d = dds.get_d3d_format();
    let (format, block) = match d3d {
        Some(D3DFormat::DXT1) => (TexFormat::Bc1, 8),
        Some(D3DFormat::DXT3) => (TexFormat::Bc2, 16),
        Some(D3DFormat::DXT5) => (TexFormat::Bc3, 16),
        _ => (TexFormat::Rgba8, 0),
    };
    let data = dds.get_data(0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut out = Vec::new();
    let mut off = 0usize;
    for level in 0..mips {
        let (lw, lh) = ((w >> level).max(1) as usize, (h >> level).max(1) as usize);
        if block > 0 {
            let size = lw.div_ceil(4) * lh.div_ceil(4) * block;
            let Some(b) = data.get(off..off + size) else { break };
            out.push(b.to_vec());
            off += size;
        } else {
            let bpp = dds.get_bits_per_pixel().context("pixel size")? as usize / 8;
            let size = lw * lh * bpp;
            let Some(b) = data.get(off..off + size) else { break };
            out.push(to_rgba(&dds, b, bpp)?);
            // Uncompressed: one level is enough for the viewer.
            break;
        }
    }
    if out.is_empty() {
        bail!("no texture data");
    }
    // Block formats need sizes that are whole blocks for every kept level.
    if block > 0 {
        let keep = out.iter().enumerate().take_while(|(l, _)| (w >> l) % 4 == 0 && (h >> l) % 4 == 0).count().max(1);
        out.truncate(keep);
    }
    Ok(TextureData { name: name.to_owned(), width: w, height: h, format, mips: out })
}

fn to_rgba(dds: &ddsfile::Dds, b: &[u8], bpp: usize) -> Result<Vec<u8>> {
    let pf = &dds.header.spf;
    let masks = (pf.r_bit_mask.unwrap_or(0), pf.g_bit_mask.unwrap_or(0), pf.b_bit_mask.unwrap_or(0), pf.a_bit_mask.unwrap_or(0));
    let chan = |v: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 255;
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        (((v & mask) >> shift) * 255 / max) as u8
    };
    let mut out = Vec::with_capacity(b.len() / bpp * 4);
    for px in b.chunks_exact(bpp) {
        let mut v = 0u32;
        for (k, &byte) in px.iter().enumerate() {
            v |= (byte as u32) << (8 * k);
        }
        out.extend_from_slice(&[chan(v, masks.0), chan(v, masks.1), chan(v, masks.2), chan(v, masks.3)]);
    }
    Ok(out)
}
