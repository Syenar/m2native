//! What the action panel asks of the world: buying and placing buildings,
//! upgrades, hiring heroes at guilds and bounty flags. The building then
//! stands at a tenth of its health, `in_build`, and peasants raise it
//! (`ai`, RepairBuildingTask).
//!
//! The menu states follow the game's state actions (Majesty2.exe):
//!
//! * CheckBuildAvailableAction (vt 0x8a9998, execute 0x621f20 -> 0x603330 ->
//!   0x6031f0): the seller's building list must hold the entity (else the
//!   button is hidden); visible commodities (vt[0x38] 0x4cf230) show, active
//!   when 0x6018d0 says the kingdom can buy: GetCost 0x4ce130 not above the
//!   treasury and the prerequisites 0x4ce5c0 (gold, heroes count, buildings,
//!   inventions, `Max count` 0x43f7c0). The cost is written on the button
//!   (0x61fd90, `trunc(cost)`).
//! * CheckBuildUpgradebleAction (0x6222b0 -> 0x6026c0): hidden at the top
//!   level (0x53bc70 answers 1 or 2), else the slot's cost, active when it
//!   can be paid and the building is ready.
//! * CheckRecruitAction (0x6224e0 -> 0x602860): the guild's unit commodity
//!   with its price.

use m2_game::buildings::hire::production::{trade_progress_step, TradeOrder, CTYPE_UNIT, MAX_QUEUE};
use m2_game::economy::prices::building_cost;
use m2_game::economy::trading::{Commodity, CommodityKind, CommodityType, Prerequisites};
use m2_game::economy::treasure::{Keeper, Kind as Treasure};
use m2_game::targets::flags::FlagKind;
use m2_sim::loco::V2;

use super::spawn::SpawnAdapter;
use super::{Event, Id, Kind, World};
use std::rc::Rc;
use m2_game::buildings::spawn::PlaceWorld;

/// Health a bought building starts with, as a share of its max: the
/// `{"Health" {value_new {rpg_building}}}` loader (0x56d2e0) sets the value
/// to 10 % of the RPG row's maximum.
pub const START_HEALTH: f32 = 0.1;

/// A button state (0x6031f0 and the state actions: 0 hidden, 1 shown but
/// inactive, 2 active).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Hidden,
    Inactive,
    Active,
}

/// A state and the cost the button shows (`None`: no text).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OfferState {
    pub offer: Offer,
    pub cost: Option<f32>,
}

impl OfferState {
    pub const HIDDEN: OfferState = OfferState { offer: Offer::Hidden, cost: None };
    pub fn of(ok: bool, cost: f32) -> OfferState {
        OfferState { offer: if ok { Offer::Active } else { Offer::Inactive }, cost: Some(cost) }
    }
}

/// A bounty flag (`Game::OrderFlag` with its order, or a fear/explore flag).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Flag {
    pub id: Id,
    pub kind: FlagKind,
    pub pos: V2,
    /// The entity an attack or protect flag stands on.
    pub target: Option<Id>,
    /// The prize, whole gold (`OrderInfo::prize = trunc(money)`, 0x4d0ab0).
    pub reward: f32,
    pub kingdom: usize,
    /// Days left (OrderInfo +0x0: `m2ProtectFlag_ActivePeriod` for protect
    /// orders, `m2FearFlag_ActivePeriod` for fear flags, else `i32::MAX`).
    pub days: i32,
    /// The heroes running the flag's quest (Order::AddHero 0x450900 on the
    /// quest's OnStart, RemoveHero 0x4507c0 on its OnStop), in start order.
    pub heroes: Vec<Id>,
    /// An explore flag was reached and paid (ExploreFlag +0x5c); it goes
    /// on the next quant.
    pub completed: bool,
}

/// `name_N` of a prerequisite: the entity and the level it must reach.
pub fn split_level(s: &str) -> (&str, Option<i64>) {
    match s.rsplit_once('_') {
        Some((name, n)) if !name.is_empty() && n.parse::<i64>().is_ok() => (name, n.parse().ok()),
        _ => (s, None),
    }
}

/// The land under a building's `build_area` box goes to the building's
/// height (0x54e8b0), in the land mesh, the land's source heightmap and
/// the network's heightfield ([`flatten_under_box`]). [I: notify 7 is taken
/// to come for the map's buildings at load and for buildings put down in
/// play.]
pub fn flatten_under(terrain: &mut m2_sim::terrain::Field, hm: &mut m2_terrain::Heightmap, mesh: Option<&mut LandMesh>, e: &super::Ent) -> (Vec<(usize, i16)>, Option<[i64; 4]>) {
    let (changed, r, _, _) = flatten_under_box(terrain, hm, mesh, e);
    (changed, r)
}

/// The map's land mesh (`{dir}/.mesh`, mesh "map") as the building-ground
/// flattening of 0x54e8b0 edits it: the vertex positions in world space
/// (the mesh is stored mirrored in y; 0x54e8b0 negates the vertex's y) and
/// the whole index list, in the file's order. On single_03 a 139 x 139
/// grid of 2.2 m, not on the heightmap's 0.5 m samples.
#[derive(Debug, Clone, Default)]
pub struct LandMesh {
    pub pos: Vec<[f32; 3]>,
    pub idx: Vec<u32>,
    /// The source samples a triangle was drawn into (`SetNodeAltitude`
    /// writes trunc(z x 100) with no BuildLODData after it), whose source
    /// height is the stored one rather than the load's L(file)
    /// ([`super::nav::lod_height`]) [O, R obs-29344].
    pub drawn: std::collections::BTreeSet<usize>,
}

impl LandMesh {
    pub fn load(vfs: &m2_vfs::Vfs, dir: &str) -> Option<LandMesh> {
        let f = m2_mesh::parse(&vfs.read(&format!("{dir}/.mesh")).ok()?).ok()?;
        let m = f.meshes.first()?;
        let fmt = m.submeshes.iter().map(|s| s.format).max_by_key(|f| m2_mesh::VertexLayout::from_format(*f).size)?;
        let at = m2_mesh::VertexLayout::from_format(fmt).position.unwrap_or(0);
        let pos = (0..m.vertex_count as usize)
            .map(|i| {
                let [x, y, z] = m.floats::<3>(i, at);
                [x, -y, z]
            })
            .collect();
        Some(LandMesh { pos, idx: m.indices.clone(), drawn: Default::default() })
    }

    /// 0x54e8b0's loop over the land mesh's index list [O, REA decompile]:
    /// each listed vertex, taken in the build box's frame (lx = |d . axis| -
    /// hx, ly = |d x axis| - hy), goes to the building's height `z` inside
    /// the box, or outside it to (1 - t) z + t z0 with t = max(lx, ly) /
    /// max(max(hx, hy) / 2, 3) while t < 1, once per call (a visited flag
    /// per vertex). At every third index (the triangle's last vertex) the
    /// triangle is drawn into the source heightmap (0x54e440) when that
    /// vertex is inside the box or has t < 1.2. Returns the samples written
    /// and the vertices moved.
    pub fn flatten(&mut self, hm: &mut m2_terrain::Heightmap, c: V2, axis: V2, half: V2, z: f32) -> (Vec<usize>, Vec<usize>) {
        let (hx, hy) = (half.x, half.y);
        let f = (hx.max(hy) * 0.5).max(3.0);
        let mut seen = vec![false; self.pos.len()];
        let mut out = Vec::new();
        let mut moved = Vec::new();
        for k in 0..self.idx.len() {
            let v = self.idx[k] as usize;
            let Some(&[px, py, pz]) = self.pos.get(v) else { continue };
            let (dx, dy) = (px - c.x, py - c.y);
            let lx = (dx * axis.x + axis.y * dy).abs() - hx;
            let ly = (axis.y * dx - axis.x * dy).abs() - hy;
            let draw = if lx >= 0.0 || ly >= 0.0 {
                let t = lx.max(ly) / f;
                if t < 1.0 && !seen[v] {
                    self.pos[v][2] = ((1.0 - t as f64) * z as f64 + pz as f64 * t as f64) as f32;
                    seen[v] = true;
                    moved.push(v);
                }
                t < 1.2
            } else {
                if !seen[v] {
                    self.pos[v][2] = z;
                    seen[v] = true;
                    moved.push(v);
                }
                true
            };
            if draw && k % 3 == 2 {
                let p = |i: usize| self.pos[self.idx[i] as usize];
                draw_triangle(hm, p(k), p(k - 1), p(k - 2), &mut out);
            }
        }
        self.drawn.extend(out.iter().copied());
        (out, moved)
    }
}

/// 0x54e440: the land-mesh triangle (a, b, c) into the source heightmap
/// [O, REA decompile]. Over the samples from PlainToNode (truncating) of
/// the triangle's lower corner to that of its upper corner, inclusive, a
/// sample whose three sub-triangles' areas (Heron) sum to the triangle's
/// within 0.001 takes the height where the vertical line through it meets
/// the triangle's plane (the highest vertex if it misses), clamped to the
/// i16 range, through `SetNodeAltitude` (scene 0x1005f5b0: trunc(h x 100),
/// the sample clamped into the map [O, REA assembly]).
fn draw_triangle(hm: &mut m2_terrain::Heightmap, a: [f32; 3], b: [f32; 3], c: [f32; 3], out: &mut Vec<usize>) {
    let cell = hm.spacing();
    let inv = 1.0 / cell;
    let [ox, oy] = hm.params;
    let node = |x: f32, y: f32| (((ox + x) * inv) as i64, ((oy + y) * inv) as i64);
    let lo = node(a[0].min(b[0]).min(c[0]), a[1].min(b[1]).min(c[1]));
    let hi = node(a[0].max(b[0]).max(c[0]), a[1].max(b[1]).max(c[1]));
    let d = |p: [f32; 3], q: [f32; 3]| ((p[0] as f64 - q[0] as f64).powi(2) + (p[1] as f64 - q[1] as f64).powi(2)).sqrt();
    let heron = |x: f64, y: f64, z: f64| {
        let s = (x + y + z) * 0.5;
        (s * (s - x) * (s - y) * (s - z)).max(0.0).sqrt()
    };
    let (ab, bc, ca) = (d(a, b), d(b, c), d(c, a));
    let area = heron(ab, bc, ca);
    let plane = triangle_plane(a, b, c);
    let (wd, ht) = (hm.width as i64, hm.height as i64);
    for ny in lo.1..=hi.1 {
        for nx in lo.0..=hi.0 {
            let p = [(nx as f32 * cell - ox), (ny as f32 * cell - oy), 0.0];
            let (pa, pb, pc) = (d(p, a), d(p, b), d(p, c));
            let sum = heron(pa, pb, ab) + heron(pb, pc, bc) + heron(pc, pa, ca);
            if (sum - area).abs() > 0.001 {
                continue;
            }
            let z = plane_height(plane, p[0], p[1]).unwrap_or_else(|| a[2].max(b[2]).max(c[2]));
            let z = z.clamp(i16::MIN as f32 + 1.0, i16::MAX as f32 - 1.0);
            let (x, y) = (nx.clamp(0, wd - 1), ny.clamp(0, ht - 1));
            let i = (y * wd + x) as usize;
            hm.cells[i].height = (z as f64 * 100.0) as i64 as i16;
            out.push(i);
        }
    }
}

/// 0x54f0b0: the plane (n, d) through a, b, c as 0x54e440 builds it [O, REA
/// assembly]: the cross product of (b - a) and (c - a) and its length in
/// the FPU's 53-bit precision (control word 0x27F, R inc-45176), n the
/// unrounded products times 1/sqrt(|n|²) each stored as f32, d = -(n . a)
/// from the unrounded n, stored as f32; below 0x9b92ec's |n|² the
/// constant normal of 0x87d1b4 (never for a land triangle) [I: taken as
/// none].
fn triangle_plane(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<[f32; 4]> {
    let s = |p: [f32; 3], i: usize| p[i] as f64 - a[i] as f64;
    let (cx, cy, cz) = (s(c, 0), s(c, 1), s(c, 2));
    let (bx, by, bz) = (s(b, 0), s(b, 1), s(b, 2));
    let n1 = cz * by - bz * cy;
    let n2 = bz * cx - cz * bx;
    let n3 = bx * cy - by * cx;
    let l2 = n2 * n2 + n3 * n3 + n1 * n1;
    if l2 <= 0.0 {
        return None;
    }
    let k = 1.0 / l2.sqrt();
    let (x, y, z) = (n1 * k, n2 * k, n3 * k);
    let d = -(x * a[0] as f64 + z * a[2] as f64 + y * a[1] as f64);
    Some([x as f32, y as f32, z as f32, d as f32])
}

/// `xGeometry::Distance(plane, line)` (geometry.dll 0x1001e930) for the
/// vertical line through (x, y, 0) as 0x54e440 asks it [O, REA assembly]:
/// the denominator n . (0, 0, 1) stored as f32, none (1e38) when its
/// magnitude is below 1e-5, else (-d - (y ny + x nx)) / it in 53-bit
/// precision, stored as f32 by the caller.
fn plane_height(pl: Option<[f32; 4]>, x: f32, y: f32) -> Option<f32> {
    let [nx, ny, nz, d] = pl?;
    let den = nz;
    if (den as f64).abs() < 1e-5f32 as f64 {
        return None;
    }
    let num = -(d as f64) - (y as f64 * ny as f64 + 0.0 * nz as f64 + nx as f64 * x as f64);
    Some((num / den as f64) as f32)
}

/// The height the building ground is flattened to: 0x53d190 spawns an
/// "m2dummy" entity at the building's position and 0x54e8b0 flattens to
/// that entity's z (+0x5c), which is the working (network) map's altitude
/// there, not the map file's z [I: the dummy is taken to stand on the
/// working map; R obs-29344: the flat source level of 11 of single_01's
/// 16 buildings is trunc(this x 100), against 0 with the file z].
/// `Altitude` (scene 0x100b3e50) [O, REA assembly]: the node from
/// PlainToNode (truncating), the four samples' h x 0.01f (indices clamped
/// into the map), each column interpolated along y first, then the two
/// along x, all in the FPU's 53-bit precision (control word 0x27F, R
/// inc-45176) with the fractions (off + p) x (1 / cell) - node unclamped;
/// the caller stores the result as f32.
pub fn dummy_z(terrain: &m2_sim::terrain::Field, p: V2) -> f32 {
    let inv = 1.0 / terrain.cell as f64;
    let ux = (terrain.off[0] as f64 + p.x as f64) * inv;
    let uy = (terrain.off[1] as f64 + p.y as f64) * inv;
    let (nx, ny) = (ux as i64, uy as i64);
    let cx = |x: i64| x.clamp(0, terrain.w as i64 - 1) as usize;
    let cy = |y: i64| y.clamp(0, terrain.h as i64 - 1) as usize;
    let h = |x: i64, y: i64| terrain.cells[cy(y) * terrain.w + cx(x)].height_cm as f64 * 0.01f32 as f64;
    let (a, b, c, d) = (h(nx, ny), h(nx + 1, ny), h(nx, ny + 1), h(nx + 1, ny + 1));
    let fy = uy - ny as f64;
    let left = (c - a) * fy + a;
    let right = (d - b) * fy + b;
    ((right - left) * (ux - nx as f64) + left) as f32
}

/// After the flattening 0x54e8b0 puts the entities near the owner back on
/// the land: `SetPlacement(0, 0)` (import 0x87df84, called at 0x54ef90)
/// on each entity of the scene's list whose distance from the owner's
/// position is below sqrt((ex² + ey²) x 2.25 + 150) for the build area's
/// half sizes (0x897ba4 = 2.25f, 0x897ba0 = 150.0f) [O, REA assembly and
/// read_bytes]; for an entity placed on the land `GetPlacementDefault`
/// (scene 0x100036e0) sets its z to `LandAltitude` (scene 0x100a50a0:
/// Altitude of eLand +0x10, the working map) [O, REA decompile]. The
/// owner itself is among them. [I: only the buildings are re-placed here;
/// the other entities' z follows the ground as they move.]
pub fn place_near(ents: &mut std::collections::BTreeMap<super::Id, super::Ent>, terrain: &m2_sim::terrain::Field, owner: super::Id) {
    let Some(o) = ents.get(&owner) else { return };
    let Some(area) = o.def.build_area else { return };
    place_around(ents, terrain, o.pos, area);
}

/// [`place_near`] around a position, for the build area `area`.
pub fn place_around(ents: &mut std::collections::BTreeMap<super::Id, super::Ent>, terrain: &m2_sim::terrain::Field, p: V2, area: [f32; 4]) {
    let [_, _, ex, ey] = area;
    let r2 = (ex * ex + ey * ey) * 2.25 + 150.0;
    for e in ents.values_mut().filter(|e| e.kind == super::Kind::Building) {
        let (dx, dy) = (e.pos.x - p.x, e.pos.y - p.y);
        if dx * dx + dy * dy < r2 {
            e.z = dummy_z(terrain, e.pos);
        }
    }
}

/// [`flatten_under`] and the world box 0x54e8b0 then hands to
/// `eLand::UpdateHeightmap` and `xNetwork::OnLandscapeChanged`: the
/// `build_area` box with its half sizes x 1.5, as an axis-aligned box
/// (`xGeometry::Construct` of the eObb2 [I: taken as the box of its
/// corners]), widened on each side by 3 x 0.5 x `Vec2::ID` = 1.5 m
/// (DAT_009b92f0 = 0.5 [O, REA read_bytes]).
///
/// With the land mesh the mesh is flattened and its triangles drawn into
/// the source heightmap `hm` ([`LandMesh::flatten`]); `UpdateHeightmap`
/// (scene 0x100a4560) then copies the source into the network's field
/// over the box's samples: eHeightmap::PlainToNode of the box (0x100b3b20:
/// from trunc(min) - 1 and trunc(max) + 1, clamped to the map) and
/// Include's loop below the upper bound, the last row and column staying
/// at the zero cell [O, REA decompile]. Without a mesh the samples are
/// flattened directly (m2_sim::terrain::Field::flatten).
/// The fourth value: the source samples written and the mesh vertices
/// moved ([`LandMesh::flatten`]), with a mesh.
#[allow(clippy::type_complexity)]
pub fn flatten_under_box(terrain: &mut m2_sim::terrain::Field, hm: &mut m2_terrain::Heightmap, mesh: Option<&mut LandMesh>, e: &super::Ent) -> (Vec<(usize, i16)>, Option<[i64; 4]>, Option<[f32; 4]>, Option<(Vec<usize>, Vec<usize>)>) {
    let Some(area) = e.def.build_area else { return (Vec::new(), None, None, None) };
    flatten_site(terrain, hm, mesh, e.pos, e.fwd, area, e.def.build_axis, false)
}

/// [`flatten_under_box`] for an owner at `pos` facing `fwd` with the
/// `build_area` obb2 `area` (center x, y, half extent x, y) and `axis`:
/// a building, or a map's "buildground" dummy ([`ground_dummies`]).
#[allow(clippy::type_complexity)]
pub fn flatten_site(terrain: &mut m2_sim::terrain::Field, hm: &mut m2_terrain::Heightmap, mesh: Option<&mut LandMesh>, pos: V2, fwd: V2, area: [f32; 4], axis: [f32; 2], load: bool) -> (Vec<(usize, i16)>, Option<[i64; 4]>, Option<[f32; 4]>, Option<(Vec<usize>, Vec<usize>)>) {
    let [cx, cy, ex, ey] = area;
    let l = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
    let f = if l > 1e-6 { V2::new(fwd.x / l, fwd.y / l) } else { V2::new(1.0, 0.0) };
    let s = V2::new(-f.y, f.x);
    let c = V2::new(pos.x + f.x * cx + s.x * cy, pos.y + f.y * cx + s.y * cy);
    // The box turns by the build_area obb2's `axis` as the grass box does
    // (logovo_ogre's (0, -1)) [I; the ogre lair's terrain regions then match
    // the game's better, R av2-35312].
    let [ax, ay] = axis;
    let f = V2::new(f.x * ax + s.x * ay, f.y * ax + s.y * ay);
    let s = V2::new(-f.y, f.x);
    let (hx, hy) = (ex * 1.5, ey * 1.5);
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p = V2::new(c.x + f.x * hx * sx + s.x * hy * sy, c.y + f.y * hx * sx + s.y * hy * sy);
        b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
    }
    let grow = 0.5f32 * 3.0;
    let area = [b[0] - grow, b[1] - grow, b[2] + grow, b[3] + grow];
    let Some(mesh) = mesh else {
        let (changed, r) = terrain.flatten(c, f, V2::new(ex, ey), dummy_z(terrain, pos));
        for &(i, h) in &changed {
            if let Some(cell) = hm.cells.get_mut(i) {
                cell.height = h;
            }
        }
        return (changed, r, Some(area), None);
    };
    let edits = mesh.flatten(hm, c, f, V2::new(ex, ey), dummy_z(terrain, pos));
    // 0x54e8b0 calls UpdateHeightmap twice with the box (0x54eee8 and,
    // after the re-placing, 0x54efac) [O; R flat-36804: two calls per
    // flatten], so the box's last column and row take two more LOD passes.
    let (mut changed, r) = update_heightmap(terrain, hm, &mesh.drawn, area, load);
    let (again, _) = update_heightmap(terrain, hm, &mesh.drawn, area, load);
    let mut seen: std::collections::BTreeMap<usize, i16> = changed.iter().copied().collect();
    seen.extend(again);
    changed = seen.into_iter().collect();
    (changed, r, Some(area), Some(edits))
}

/// A sample of the field after `eLand::UpdateHeightmap` over it (see
/// [`update_heightmap`]): height and pass-ability type. Include copies
/// the type only when the source's type bits are not 0, but the fill left
/// 0 there, so the result is the source's type either way; on the first
/// row it is sample (0, 0)'s, as at load. A source at or below 0 cm is not
/// written: the fill, height 0, type 1; except for the map's buildground
/// dummies at load (`load`), whose boxes keep such samples as an Include
/// into an empty map writes them (see [`update_heightmap`]).
pub fn updated_cell(hm: &m2_terrain::Heightmap, pp: &[u8; 256], i: usize, drawn: bool, load: bool) -> (i16, u16) {
    let src = hm.cells[i];
    // The source grid holds the file's heights after its BuildLODData,
    // and drawn triangles' heights as written.
    let s = if drawn { src.height } else { super::nav::lod_height(src.height) };
    if s <= 0 && !load {
        return (0, super::nav::FILL_TYPE);
    }
    let ty = hm.cells[if i < hm.width as usize { 0 } else { i }];
    (super::nav::lod_height(super::nav::include_height(s)), (pp[ty.pass as usize] & 0xf) as u16)
}

/// `eLand::UpdateHeightmap` (scene 0x100a4560) over a world box: over the
/// box's samples (see [`flatten_under_box`]) the field is filled with the
/// zero cell (0x101b15bc: height 0, type 1) and the source copied in
/// through `eHeightmap::Include` (0x100b5e70), which, into a map that is
/// not empty, writes a sample only where the source's altitude is above
/// the one there (0 after the fill): then the type (when the source's
/// type bits are not 0; on the first row sample (0, 0)'s, as at load) and
/// [`super::nav::include_height`] [O, REA decompile of 0x100b5e70 at 0x100b66b5].
/// A source at or below 0 cm stays as the fill (height 0, type 1).
/// At load (`load`, the map's buildground dummies) it does not: there the
/// game's network keeps such samples as the source has them, as an
/// Include into an empty map (0x100b5e70 with no LOD data: every sample
/// written) or `eLand::Rebuild` (0x100a4d60) would [R pnet13-25476:
/// 13_giant_ogre's logovo_skeleton dummy 2477, whose box reaches the
/// lake's shallow water at (-171.5, 84), leaves those samples shallow
/// water; all 10,815 terrain regions then match, single_01's 5,520 and
/// single_03's still match]. Rebuild is not called (no code reference in
/// scene.dll, not imported by the exe); the empty-map Include is
/// `eLand::Create` (0x100a4850, from LoadLocal 0x100a4b1e) [O, REA].
/// Whether the dummies flatten before it is [I].
/// Returns the samples whose height or type changed and their rectangle
/// (normals rebuilt there).
pub fn update_heightmap(terrain: &mut m2_sim::terrain::Field, hm: &m2_terrain::Heightmap, drawn: &std::collections::BTreeSet<usize>, area: [f32; 4], load: bool) -> (Vec<(usize, i16)>, Option<[i64; 4]>) {
    let inv = 1.0 / 0.5f32;
    let [ox, oy] = hm.params;
    let pp = super::nav::pp_table(hm);
    let (w, h) = (terrain.w as i64, terrain.h as i64);
    let x0 = (((ox + area[0]) * inv) as i64 - 1).max(0);
    let y0 = (((oy + area[1]) * inv) as i64 - 1).max(0);
    let x1 = (((ox + area[2]) * inv) as i64 + 1).min(w - 1);
    let y1 = (((oy + area[3]) * inv) as i64 + 1).min(h - 1);
    let mut out = Vec::new();
    let mut r: Option<[i64; 4]> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * w + x) as usize;
            let (nh, bits) = updated_cell(hm, &pp, i, drawn.contains(&i), load);
            let c = &mut terrain.cells[i];
            let changed = c.height_cm != nh || c.bits & 0xf != bits;
            c.height_cm = nh;
            c.bits = (c.bits & !0xf) | bits;
            if changed {
                out.push((i, nh));
            }
            r = Some(match r {
                None => [x, y, x + 1, y + 1],
                Some(q) => [q[0].min(x), q[1].min(y), q[2].max(x + 1), q[3].max(y + 1)],
            });
        }
    }
    // Include ends with BuildLODData over its node box, whose loops run to
    // the upper corner inclusive (to min(width, hi + 1), 0x100b52f0) while
    // Include's own stop below it: the box's last column and row, inside
    // the map, are rewritten as nav::lod_height without being copied again
    // [O, REA decompile of 0x100b52f0 and 0x100b5e70; R flat-36804].
    if x0 < x1 && y0 < y1 {
        let edge = (y0..=y1.min(h - 1)).map(|y| (x1, y)).filter(|_| x1 < w).chain((x0..x1).map(|x| (x, y1)).filter(|_| y1 < h));
        for (x, y) in edge {
            let i = (y * w + x) as usize;
            let c = &mut terrain.cells[i];
            let nh = super::nav::lod_height(c.height_cm);
            if nh != c.height_cm {
                c.height_cm = nh;
                out.push((i, nh));
            }
        }
    }
    if let Some(q) = r {
        terrain.build_normals((q[0], q[1]), (q[2].min(w - 1), q[3].min(h - 1)));
    }
    (out, r)
}

/// The grass manager's cell grid (xGrass::eManager: cell size +0x10, first
/// cell +0x1c/+0x20, width and height +0x24/+0x28), from the map's `.grass`.
#[derive(Debug, Clone, Copy)]
pub struct GrassGrid {
    pub rect: [i32; 4],
    pub cell: f32,
}

impl GrassGrid {
    pub fn load(vfs: &m2_vfs::Vfs, dir: &str) -> Option<GrassGrid> {
        let g = m2_terrain::parse_grass(&vfs.read(&format!("{dir}/.grass")).ok()?).ok()?;
        (g.param > 0.0).then_some(GrassGrid { rect: g.rect, cell: g.param })
    }
}

/// The grass clearing under a building's `build_area` (0x545980, from the
/// end of 0x54e8b0) as far as the synced generator sees it [O, assembly]:
/// the zone's 2-D box (eBox3 of the obb, z 0) and that box widened on each
/// side by m2GrassRemoveAreaScale (0.5) of its size; over the grid cells
/// from WorldToCell(outer min) to WorldToCell(outer max) + 1, clipped to
/// the grid (0x54bb40), a cell whose centre ((i + 0.5) * cell) lies in the
/// box (bounds included) is cleared without a draw, one that lies only in
/// the widened box takes one draw (cleared when falloff * ((r >> 8) % 200)
/// is below m2GrassRemoveProb, grass is drawn by the renderer only). Only
/// while the grass manager is active: here, when the map has a `.grass`
/// [I]; WorldToCell is taken as floor(p / cell) [I]. Returns the draws.
pub fn clear_grass(g: Option<&GrassGrid>, e: &super::Ent, rng: &mut m2_sim::num::Lcg) -> u32 {
    let Some(area) = e.def.build_area else { return 0 };
    clear_grass_at(g, e.pos, e.fwd, area, e.def.build_axis, rng)
}

/// [`clear_grass`] for a `build_area` box `area` (centre and half sizes in
/// the owner's frame) of an owner at `pos` facing `fwd`, turned by `axis`.
/// At load the map's buildground dummies clear it, each at the end of its
/// flatten, and the map's buildings do not [R loadsteps13-44820: 13's 31
/// dummies make the game's 11,666 draws at 0x545cbc, where its buildings'
/// areas make 10,993; single_03's 22 make its 14,066 either way].
pub fn clear_grass_at(g: Option<&GrassGrid>, pos: V2, fwd: V2, area: [f32; 4], axis: [f32; 2], rng: &mut m2_sim::num::Lcg) -> u32 {
    let (Some(g), [cx, cy, ex, ey]) = (g, area) else { return 0 };
    let l = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
    let f = if l > 1e-6 { V2::new(fwd.x / l, fwd.y / l) } else { V2::new(1.0, 0.0) };
    let s = V2::new(-f.y, f.x);
    let c = V2::new(pos.x + f.x * cx + s.x * cy, pos.y + f.y * cx + s.y * cy);
    // The box is the world box of the zone's obb2, turned by its `axis`
    // (logovo_ogre's build_area has axis (0, -1)) [O, 0x54e8b0].
    let [ax, ay] = axis;
    let a = V2::new(f.x * ax + s.x * ay, f.y * ax + s.y * ay);
    let b = V2::new(-a.y, a.x);
    let hx = a.x.abs() * ex + b.x.abs() * ey;
    let hy = a.y.abs() * ex + b.y.abs() * ey;
    let (min, max) = ([c.x - hx, c.y - hy], [c.x + hx, c.y + hy]);
    let k = m2_game::buildings::consts::GRASS_REMOVE_AREA_SCALE.compiled;
    let w = [(max[0] - min[0]) * k, (max[1] - min[1]) * k];
    let (omin, omax) = ([min[0] - w[0], min[1] - w[1]], [max[0] + w[0], max[1] + w[1]]);
    let cell = |p: f32| (p / g.cell).floor() as i32;
    let (x0, y0) = (cell(omin[0]).max(g.rect[0]), cell(omin[1]).max(g.rect[1]));
    let (x1, y1) = ((cell(omax[0]) + 1).min(g.rect[2]), (cell(omax[1]) + 1).min(g.rect[3]));
    let mut n = 0;
    for x in x0..x1 {
        for y in y0..y1 {
            let (px, py) = ((x as f32 + 0.5) * g.cell, (y as f32 + 0.5) * g.cell);
            let inner = min[0] <= px && px <= max[0] && min[1] <= py && py <= max[1];
            let outer = omin[0] <= px && px <= omax[0] && omin[1] <= py && py <= omax[1];
            if !inner && outer {
                rng.next_raw();
                n += 1;
            }
        }
    }
    n
}

impl World {
    /// The living buildings of def `raw` a kingdom owns.
    pub fn owned<'a>(&'a self, k: usize, raw: &'a str) -> impl Iterator<Item = &'a super::Ent> + 'a {
        self.ents.values().filter(move |e| e.kind == Kind::Building && e.alive && e.kingdom == Some(k) && e.def.name.eq_ignore_ascii_case(raw))
    }

    /// Heroes of a kingdom (the `heroes count` prerequisite, 0x43ea60).
    pub fn heroes(&self, k: usize) -> usize {
        self.ents.values().filter(|e| e.is_unit() && e.alive && e.kingdom == Some(k) && e.has_class("hero")).count()
    }

    /// The prerequisite chain of 0x4ce5c0 the world can answer. A
    /// `buildings` entry `name_N` needs a finished `name` at level N (level
    /// 1 is the building as bought) [I: the helper is called through a
    /// vtable, 0x43f030]; an invention (0x43e420 -> 0x644840) is asked of
    /// the seller's own Laboratory ([`World::invented_at`]) [O]; without a
    /// seller (the autoplay's planner) of the kingdom's record [I: the
    /// game warns and refuses a NULL building for a non-global one].
    pub fn prerequisites_met(&self, k: usize, at: Option<Id>, p: &Prerequisites) -> bool {
        if p.gold.is_some_and(|g| self.treasury(Some(k)) < g) {
            return false;
        }
        if p.heroes_count.is_some_and(|n| (self.heroes(k) as i64) < n) {
            return false;
        }
        let built = |s: &String| {
            let (name, level) = split_level(s);
            self.owned(k, name).any(|e| !e.in_build && level.is_none_or(|l| e.upgrade.unwrap_or(0) + 1 >= l))
        };
        p.buildings.iter().all(built) && p.inventions.iter().all(|i| match at {
                Some(b) => self.invented_at(b, i),
                None => self.invented(k, i),
            }) && self.quest_allows(p)
    }

    /// CommodityQuestHelper::IsAllowed (0x43d420): a mission's `quest_helper`
    /// quest must be won (state +0xc == 1); one the script lacks fails
    /// ("can not find quest"); none, empty or " " passes [O].
    pub fn quest_allows(&self, p: &Prerequisites) -> bool {
        match p.quest.as_deref() {
            None | Some("") | Some(" ") => true,
            Some(q) => self.mission.quest_state(q) == Some(m2_game::mission::QuestState::Victory),
        }
    }

    /// 0x58c8b0, a commodity's own visibility: its `is_enabled` (set by the
    /// mission file, [`m2_game::economy::trading::Shops::apply_mission`]) and its version [O].
    pub fn commodity_ok(&self, c: &Commodity) -> bool {
        c.enabled && self.version_ok(c.version)
    }

    /// 0x486aa0 (from the commodity checks 0x4cf230, 0x440f90, 0x444c50;
    /// also slot 0x1c of the prerequisites vtable 0x88aaf0): every
    /// prerequisite building at level L can still be had [O, assembly]:
    /// * no shop sells it (0x449730 finds no seller): a building of that
    ///   kind in the world whose upgrade cap (+0x210, when set; the cap
    ///   0x53bb40 reads first [I: set from the def's max upgrade]) + 1 is
    ///   below L makes it unreachable;
    /// * else, for each commodity selling it (shop order): the commodity
    ///   must show (vt+0x38 [I: taken as the version, micropayment and
    ///   reachability checks m2 applies to a building offer]), its max
    ///   upgrade (+0x408) and the mission's `upgrades_limitations`
    ///   `max_up_level` (through 0x539b50; none = no limit) must reach L;
    ///   then, when L > 1 and the building has upgrades, the answer is
    ///   that of the prerequisites of its upgrade to L (0x53c6d0 with
    ///   L - 2: false when it has no such upgrade), and the prerequisites
    ///   after this one are not looked at (the function returns there).
    pub fn prereq_reachable(&self, p: &Prerequisites) -> bool {
        self.prereq_reachable_at(p, 0)
    }

    fn prereq_reachable_at(&self, p: &Prerequisites, depth: u32) -> bool {
        if depth > 8 {
            return true;
        }
        for s in &p.buildings {
            let (name, level) = split_level(s);
            let l = level.unwrap_or(1);
            let sold: Vec<&Commodity> = self
                .shops
                .all(CommodityType::Buildings)
                .filter(|(_, c)| matches!(&c.kind, CommodityKind::Building { entity, .. } if entity.eq_ignore_ascii_case(name)))
                .map(|(_, c)| c)
                .collect();
            if sold.is_empty() {
                let low = self.ents.values().any(|e| e.kind == Kind::Building && e.def.name.eq_ignore_ascii_case(name) && self.upgrade_cap(e).is_some_and(|c| c + 1 < l));
                if low {
                    return false;
                }
                continue;
            }
            for c in sold {
                let CommodityKind::Building { max_upgrade, prerequisites, upgrade_prerequisites, .. } = &c.kind else { continue };
                let shown = self.commodity_ok(c) && micropayment_shown(name) && self.prereq_reachable_at(prerequisites, depth + 1);
                let limit = self.script.upgrade_limits.get(&name.to_ascii_lowercase()).copied().unwrap_or(i64::MAX);
                if !shown || max_upgrade.is_some_and(|m| m < l) || limit < l {
                    return false;
                }
                let slots = self.defs.peek(name).and_then(|d| d.upgrades.as_ref().map(|u| u.slots.len() as i64)).unwrap_or(0);
                if l > 1 && slots > 0 {
                    // 0x53c6d0: upgrade index L - 2 (the shop's
                    // `Upgrades prerequsity` entry L - 1).
                    if l - 2 >= slots {
                        return false;
                    }
                    let up = upgrade_prerequisites.iter().find(|(k, _)| *k == l - 1).map(|(_, p)| p.clone()).unwrap_or_default();
                    return self.prereq_reachable_at(&up, depth + 1);
                }
            }
        }
        true
    }

    /// 0x43e660 (on the commodity's prerequisites, from 0x4cf230): the
    /// invention commodities of every shop that sell a prerequisite
    /// invention (0x449800, at most 4) are asked whether they show
    /// (vt[0x38]); one that does not and is sold by the same shop
    /// (+0x110 -> +0x288 against the commodity's own) hides the commodity
    /// [O]. An invention commodity's vt[0x38] is 0x444c50
    /// ([`Self::invention_commodity_shown`]).
    fn prereq_inventions_shown(&self, seller: Id, p: &Prerequisites) -> bool {
        let Some(shop) = self.ents.get(&seller).and_then(|s| self.shops.by_entity(&s.def.name)) else { return true };
        p.inventions.iter().all(|inv| {
            shop.list(CommodityType::Inventions)
                .iter()
                .filter(|c| matches!(&c.kind, CommodityKind::Invention { invention, .. } if invention.eq_ignore_ascii_case(inv)))
                .take(4)
                .all(|c| self.invention_commodity_shown(c))
        })
    }

    /// CommodityInvention vt+0x38 (0x444c50, vtable slot 0x885d6c where
    /// the other commodities have 0x58c8b0) [O]: in game the store filter
    /// on the invention's name ([`STORE_INVENTIONS`]), then the commodity's
    /// own visibility 0x58c8b0, then 0x486aa0 and the prerequisites' slot
    /// 0x1c on its prerequisites (an invention commodity has none in the
    /// shipped shops [I], so they pass).
    pub fn invention_commodity_shown(&self, c: &Commodity) -> bool {
        let store = match &c.kind {
            CommodityKind::Invention { invention, .. } => micropayment_shown(invention),
            _ => true,
        };
        store && self.commodity_ok(c)
    }

    pub(crate) fn seller_commodity(&self, seller: Id, t: CommodityType, f: impl Fn(&Commodity) -> bool) -> Option<&Commodity> {
        let s = self.ents.get(&seller)?;
        let shop = self.shops.by_entity(&s.def.name).filter(|sh| self.version_ok(sh.version))?;
        shop.list(t).iter().find(|c| self.commodity_ok(c) && f(c))
    }

    /// 0x40afa0: a version of an expansion (1..=3) shows only in that
    /// edition or a later one; the original and the paypacks always show.
    /// Commodities pass it for themselves and their shop (0x58c8b0) [O].
    pub fn version_ok(&self, v: m2_game::economy::trading::Version) -> bool {
        let n = v as i32;
        let ed = match self.vfs.edition() {
            m2_vfs::Edition::Base => 0,
            m2_vfs::Edition::Expansion(e) => e as i32,
        };
        !(1..=3).contains(&n) || n <= ed
    }

    /// GetCost (0x4ce130): the price raised for each one the kingdom has.
    pub fn building_price(&self, k: usize, c: &Commodity) -> f32 {
        let CommodityKind::Building { entity, .. } = &c.kind else { return c.money() };
        let n = self.owned(k, entity).count() as u32;
        let coef = m2_game::economy::consts::Settings::shipped().building_cost_coefficient;
        building_cost(&c.base_cost(), n, coef).map_or(c.money(), |t| t.get(Treasure::Money))
    }

    /// CheckBuildAvailableAction for building `raw` at `seller`.
    pub fn build_offer(&self, seller: Id, raw: &str) -> OfferState {
        // 0x603330 asks only that the seller is alive (0x43b6e0), has a shop
        // with a list (0x58a880) and the commodity passes (0x6018d0) [O]: an
        // upgrading castle still sells (single_03 with the Kingdom Bot: the
        // castle upgraded at 10 s and sold guild_rogue at 16 s and
        // guild_hunter at 25 s while its health rose [R]). A building still
        // going up for the first time sells nothing [I].
        let Some(s) = self.ents.get(&seller).filter(|s| s.alive && !(s.in_build && s.upgrade.unwrap_or(0) == 0)) else { return OfferState::HIDDEN };
        let Some(k) = s.kingdom else { return OfferState::HIDDEN };
        let Some(c) = self.seller_commodity(seller, CommodityType::Buildings, |c| matches!(&c.kind, CommodityKind::Building { entity, .. } if entity.eq_ignore_ascii_case(raw))) else {
            return OfferState::HIDDEN;
        };
        let CommodityKind::Building { max_count, prerequisites, .. } = &c.kind else { return OfferState::HIDDEN };
        // 0x4cf230: the shop of the building sold passes the version test
        // too (a temple of an expansion stays out of the original game).
        if self.shops.by_entity(raw).is_some_and(|sh| !self.version_ok(sh.version)) {
            return OfferState::HIDDEN;
        }
        if !micropayment_shown(raw) || !self.prereq_inventions_shown(seller, prerequisites) || !self.prereq_reachable(prerequisites) {
            return OfferState::HIDDEN;
        }
        let cost = self.building_price(k, c);
        let room = max_count.is_none_or(|m| (self.owned(k, raw).count() as i64) < m);
        OfferState::of(self.treasury(Some(k)) >= cost && room && self.prerequisites_met(k, Some(seller), prerequisites), cost)
    }

    /// The building can stand at `pos`: dry walkable land clear of other
    /// buildings (the spawn probe), explored by the player.
    pub fn can_place(&mut self, raw: &str, pos: V2) -> bool {
        if self.fog.as_ref().zip(self.player).is_some_and(|(f, p)| f.fogged(p, pos.x, pos.y)) {
            return false;
        }
        let mut a = SpawnAdapter { w: self };
        let Some(probe) = a.probe_create(raw) else { return false };
        a.footprint_fits(probe, [pos.x, pos.y, 0.0])
    }

    /// Buy building `raw` from `seller` and lay it out at `pos` facing
    /// `fwd`: the kingdom pays GetCost (BuyBuildingOrderCallback 0x586580
    /// spawns it), it starts at [`START_HEALTH`] and `in_build`.
    pub fn build(&mut self, seller: Id, raw: &str, pos: V2, fwd: V2) -> Option<Id> {
        if !self.can_place(raw, pos) {
            return None;
        }
        self.build_here(seller, raw, pos, fwd)
    }

    /// [`Self::build`] without the port's placement test: for a point the
    /// place finder already took (its 0x684ca0 test: the build-area
    /// conditions of 0x5420a0 for a def with a build area).
    fn build_here(&mut self, seller: Id, raw: &str, pos: V2, fwd: V2) -> Option<Id> {
        if self.build_offer(seller, raw).offer != Offer::Active {
            return None;
        }
        let k = self.ents.get(&seller)?.kingdom?;
        let c = self.seller_commodity(seller, CommodityType::Buildings, |c| matches!(&c.kind, CommodityKind::Building { entity, .. } if entity.eq_ignore_ascii_case(raw)))?;
        let cost = self.building_price(k, c);
        self.kingdoms.list.get_mut(k)?.add(Treasure::Money, -cost).ok()?;
        let req = m2_game::buildings::spawn::BuildingSpawn {
            raw,
            owner: seller,
            relation: Some(m2_game::buildings::spawn::data::Relation::Same),
            pos: [pos.x, pos.y, self.ground(pos)],
            dir: [fwd.x, fwd.y, 0.0],
        };
        let id = m2_game::buildings::spawn::SpawnWorld::spawn_building(&mut SpawnAdapter { w: self }, &req)?;
        let e = self.ents.get_mut(&id)?;
        e.hp = e.max_hp * START_HEALTH;
        e.in_build = true;
        e.site = Some(START_HEALTH * 100.0);
        // Nothing comes out of a building site.
        e.spawner_on = false;
        self.place_approach(id);
        Some(id)
    }

    /// CheckBuildUpgradebleAction: the next level's cost, hidden at the top.
    pub fn upgrade_offer(&self, b: Id) -> OfferState {
        let Some(e) = self.ents.get(&b).filter(|e| e.alive && e.kind == Kind::Building) else { return OfferState::HIDDEN };
        let (Some(k), Some(def)) = (e.kingdom, e.def.upgrades.as_ref()) else { return OfferState::HIDDEN };
        let cur = e.upgrade.unwrap_or(0);
        // `Max upgrade` of the castle's offer caps the def's slots (0x4cf510).
        let shop_max = self.shops.all(CommodityType::Buildings).find_map(|(_, c)| match &c.kind {
            CommodityKind::Building { entity, max_upgrade, .. } if entity.eq_ignore_ascii_case(&e.def.name) => *max_upgrade,
            _ => None,
        });
        // The upgrade count (0x53bb40): the entity's cap (+0x210) when set,
        // else the mission's `upgrades_limitations` `max_up_level` - 1
        // (0x53cad0, the limit's other reader), else every slot [O].
        let mission_max = self.script.upgrade_limits.get(&e.def.name.to_ascii_lowercase()).copied();
        let cap = match self.upgrade_cap(e) {
            Some(c) => c,
            None => mission_max.map_or(i64::MAX, |m| m - 1),
        };
        let max = (def.slots.len() as i64).min(cap).min(shop_max.map_or(i64::MAX, |m| m - 1));
        let Some(slot) = def.slots.get(cur as usize).filter(|_| cur < max) else { return OfferState::HIDDEN };
        let cost: f32 = slot.cost.iter().filter(|(r, _)| r.eq_ignore_ascii_case("money")).map(|(_, v)| *v).sum();
        let pre = self.upgrade_prerequisites(b);
        let ok = !e.in_build && self.treasury(Some(k)) >= cost && pre.is_none_or(|p| self.prerequisites_met(k, Some(e.id), &p));
        OfferState::of(ok, cost)
    }

    /// PopulationManager free 0x418860 for kingdom `k`: max (+0) less
    /// reserved (+4) less the member vector's length (+0x14..+0x18, a smart
    /// vector whose deleted entries stay as empty slots) [O]. The console's
    /// FreePopulationPointsCount (0x418d00) prints the same sum.
    pub fn population_free(&self, k: usize) -> i64 {
        self.population.free(k as u32)
    }

    /// CommodityUnit +0x13c, `Need population points` (reader 0x4414f0):
    /// whether hiring `raw` from `guild` goes through the PopulationManager.
    pub(crate) fn needs_population(&self, guild: Id, raw: &str) -> bool {
        self.seller_commodity(guild, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(raw)))
            .is_some_and(|c| matches!(&c.kind, CommodityKind::Unit { need_population_points: true, .. }))
    }

    /// The castle shop's `Upgrades prerequsity` of `b`'s next level.
    pub fn upgrade_prerequisites(&self, b: Id) -> Option<Prerequisites> {
        let e = self.ents.get(&b)?;
        let cur = e.upgrade.unwrap_or(0);
        self.shops.all(CommodityType::Buildings).find_map(|(_, c)| match &c.kind {
            CommodityKind::Building { entity, upgrade_prerequisites, .. } if entity.eq_ignore_ascii_case(&e.def.name) => {
                upgrade_prerequisites.iter().find(|(l, _)| *l == cur + 1).map(|(_, p)| p.clone())
            }
            _ => None,
        })
    }

    /// The entity's own upgrade cap (Upgrades +0x210, 0x53bb40 reads it
    /// first): the map entity's `{"upgrades" {max_upgrade N}}` when the map
    /// sets one, else the def's; `None` when neither does [O; R kai-tp-3824:
    /// 12_tradepost's castle, `max_upgrade 0` on the map, stayed 1500 of
    /// 1500 for 677 s under the Kingdom Bot with 50000 gold].
    pub fn upgrade_cap(&self, e: &super::Ent) -> Option<i64> {
        if let Some(&c) = self.map_upgrade_cap.get(&e.id).filter(|_| !e.spawned) {
            return Some(c);
        }
        e.def.upgrades.as_ref().map(|u| u.max_upgrade as i64).filter(|&m| m >= 0)
    }

    /// GotoNextUpgrade (0x53bcf0): pay, raise max health by the slot's
    /// health (the value stays, so peasants build the new part) and mark it
    /// `in_build`.
    pub fn upgrade(&mut self, b: Id) -> bool {
        if self.upgrade_offer(b).offer != Offer::Active {
            return false;
        }
        let e = &self.ents[&b];
        let (k, cur) = (e.kingdom.unwrap(), e.upgrade.unwrap_or(0));
        let slot = e.def.upgrades.as_ref().unwrap().slots[cur as usize].clone();
        let cost: f32 = slot.cost.iter().filter(|(r, _)| r.eq_ignore_ascii_case("money")).map(|(_, v)| *v).sum();
        if self.kingdoms.list[k].add(Treasure::Money, -cost).is_err() {
            return false;
        }
        let e = self.ents.get_mut(&b).unwrap();
        e.max_hp += slot.health;
        e.upgrade = Some(cur + 1);
        e.in_build = true;
        e.site = Some(e.hp / e.max_hp * 100.0);
        // The next level's zones (the upgrade's model; [I] when the game
        // swaps them).
        if !e.def.obstacles.is_empty() {
            self.raise_obstacles(b);
        }
        self.refresh_door(b, cur);
        true
    }

    /// CheckRecruitAction for hero `raw` at `guild` (0x6224e0 -> 0x602860)
    /// [O, REA kai-decomp]: its price; active when the treasury holds it
    /// (0x6560a0), the guild's queue has room (0x5afca0: the building's
    /// production queue, hires and research alike, under 4), the heroes of
    /// the type living at the guild (0x4864b0) plus recruit actions not yet
    /// applied (0x6358b0, none in the port) plus those queued (0x603540)
    /// stay under the commodity's `Max count` (+0xd4), the seller can order
    /// (0x57e430) and the guild is not under construction: an upgrading
    /// guild (+0x74 with 0x544400) still recruits.
    pub fn hire_offer(&self, guild: Id, raw: &str) -> OfferState {
        let Some(g) = self.ents.get(&guild).filter(|g| g.alive) else { return OfferState::HIDDEN };
        let Some(k) = g.kingdom else { return OfferState::HIDDEN };
        let Some(c) = self.seller_commodity(guild, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(raw))) else {
            return OfferState::HIDDEN;
        };
        let CommodityKind::Unit { max_count, buildings, .. } = &c.kind else { return OfferState::HIDDEN };
        if buildings.as_ref().is_some_and(|b| !self.prereq_reachable(&Prerequisites { buildings: vec![b.clone()], ..Default::default() })) {
            return OfferState::HIDDEN;
        }
        let price = c.money();
        let have = self.ents.values().filter(|e| e.alive && e.home == Some(guild) && e.def.name.eq_ignore_ascii_case(raw)).count() + g.hire.iter().filter(|o| o.name.eq_ignore_ascii_case(raw)).count();
        let room = self.production_list(guild).len() < MAX_QUEUE && max_count.is_none_or(|m| (have as i64) < m);
        let extra = buildings.as_ref().is_none_or(|b| self.prerequisites_met(k, None, &Prerequisites { buildings: vec![b.clone()], ..Default::default() }));
        let constructing = g.in_build && g.upgrade.unwrap_or(0) == 0;
        OfferState::of(!constructing && room && extra && self.treasury(Some(k)) >= price, price)
    }

    /// RecruitHeroAction: pay and queue the hero; it comes out of the door
    /// when its `Production time` has run (RecruitHeroOrderCallback 0x5862a0).
    pub fn order_hero(&mut self, guild: Id, raw: &str) -> bool {
        let st = self.hire_offer(guild, raw);
        if st.offer != Offer::Active {
            return false;
        }
        let Some(c) = self.seller_commodity(guild, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(raw))) else { return false };
        let time = c.production_time.unwrap_or(0.0);
        let k = self.ents[&guild].kingdom.unwrap();
        if self.kingdoms.list[k].add(Treasure::Money, -st.cost.unwrap_or(0.0)).is_err() {
            return false;
        }
        self.ents.get_mut(&guild).unwrap().hire.push(TradeOrder { name: raw.to_owned(), ctype: CTYPE_UNIT, progress: 0.0, time });
        // CommodityUnit vt[13] 0x441030: with +0x13c set, reserved += 1
        // for the buyer's kingdom (0x418cc0) [O; called when the order is
        // placed, I].
        if self.needs_population(guild, raw) {
            self.population.reserve(k as u32);
        }
        true
    }

    /// A building's production list as ProductionPanel shows it (0x5af5a0
    /// lists the ProductionManager's requests of the building): its hire
    /// orders, then its research, front first. Each is (name, research,
    /// progress 0..1).
    pub fn production_list(&self, building: Id) -> Vec<(String, bool, f32)> {
        let Some(e) = self.ents.get(&building) else { return Vec::new() };
        let mut v: Vec<(String, bool, f32)> = e.hire.iter().map(|o| (o.name.clone(), false, o.progress)).collect();
        if let Some(q) = self.magic.labs.get(&building) {
            v.extend(q.iter().map(|r| (r.invention.clone(), true, r.progress)));
        }
        v
    }

    /// DeleteProductionRequestUserAction (ctor 0x636060, vtable 0x8abbdc,
    /// apply slot 3 0x636230) [O, REA kai-decomp]. The ctor finds the
    /// request by the building's id and the name (0x5af970) and keeps its
    /// price (+0x54; with no request found, the shop's current price
    /// 0x57ddb0 / 0x57c6a0) at action +0x24; when that is at least 1e-5 it
    /// adds it to the local player's *reservable* money (0x656080,
    /// kingdom +0x4054c, not the treasury) so the UI can spend it at once.
    /// The apply takes it off again (0x656080 with -price) and cancels the
    /// request in the production manager (0x57e5f0): the treasury refund
    /// happens there, in the seller's cancel 0x58a710, and only while the
    /// seller still holds the order (IsDone 0x57bd50 false): commodity
    /// vt+0x18 (the price for the seller owner's kingdom, i.e. the current
    /// price) is added to the order's purse (0x4b17a0 / AddAll 0x4b1380,
    /// which through Kingdom::Add also raises the reservable money). A
    /// request with +0x58 clear also lowers a per-building count (map on
    /// extender 0xacfbbc, 0x5800a0; meaning not traced), and the UI record
    /// is erased (0x5b0a30 / 0x5b0ba0). The port refunds the shop's current
    /// price of the hero or the invention while it is still queued, as the
    /// seller cancel does; the reservable money is not modelled per action.
    pub fn cancel_production(&mut self, building: Id, index: usize) -> bool {
        let Some(e) = self.ents.get(&building).filter(|e| e.alive) else { return false };
        let Some(k) = e.kingdom else { return false };
        let hires = e.hire.len();
        let refund = if index < hires {
            let raw = e.hire[index].name.clone();
            let price = self
                .seller_commodity(building, CommodityType::Units, |c| matches!(&c.kind, CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(&raw)))
                .map(|c| c.money())
                .or_else(|| self.hire_price(&raw))
                .unwrap_or(0.0);
            // CommodityUnit vt[14] 0x441070: reserved -= 1 (0x418ce0) [O;
            // called on cancel, I].
            if self.needs_population(building, &raw) {
                self.population.release(k as u32);
            }
            self.ents.get_mut(&building).unwrap().hire.remove(index);
            price
        } else {
            let Some(q) = self.magic.labs.get_mut(&building) else { return false };
            let Some(r) = (index - hires < q.len()).then(|| q.remove(index - hires)) else { return false };
            if q.is_empty() {
                self.magic.labs.remove(&building);
            }
            self.invention_db.find(&r.invention).map_or(0.0, |i| self.invention_db.items[i].price)
        };
        if refund.abs() >= 1e-5 {
            let _ = self.kingdoms.list[k].add(Treasure::Money, refund);
        }
        true
    }

    /// The seller quant (0x589810) for hire queues: the front order moves
    /// by `dt / time`; at 1 the hero steps out.
    pub(super) fn production(&mut self, delta: f32) {
        let ids: Vec<Id> = self.ents.iter().filter(|(_, e)| !e.hire.is_empty()).map(|(i, _)| *i).collect();
        for id in ids {
            let e = self.ents.get_mut(&id).unwrap();
            if !e.alive || e.hp <= 0.0 {
                continue;
            }
            let front = &mut e.hire[0];
            front.progress = trade_progress_step(front.progress, delta, front.time);
            if front.progress >= 1.0 {
                let o = e.hire.remove(0);
                let (k, at) = (e.kingdom, e.approach.or(e.door).unwrap_or(e.pos));
                let unit = self.spawn_unit_at(&o.name, at, k, Some(id));
                // RecruitHeroOrderCallback 0x5862a0: with +0x13c set, the
                // new unit's kingdom gets reserved -= 1 (0x418ce0) and the
                // unit as a member (0x418c60, no duplicates) [O].
                if let (Some(u), true) = (unit, self.needs_population(id, &o.name)) {
                    if let Some(uk) = self.ents[&u].kingdom {
                        self.population.release(uk as u32);
                        self.population.add(uk as u32, m2_game::buildings::hire::EntityId(u));
                    }
                }
            }
        }
    }

    /// A building's obstacle zones in world space for upgrade `level`:
    /// unnamed zones and those of the highest `_lN` level not above it (a
    /// map instance lists the other levels' zones in `areadisable`; [I] for
    /// buildings raised in play).
    pub fn building_outlines(&self, id: Id, level: i64) -> Vec<super::nav::Outline> {
        let Some(e) = self.ents.get(&id) else { return Vec::new() };
        let lv = e.def.obstacles.iter().filter_map(|o| o.level()).filter(|&l| l <= level).max();
        let side = V2::new(-e.fwd.y, e.fwd.x);
        e.def
            .obstacles
            .iter()
            .filter(|o| o.level().is_none() || o.level() == lv)
            .map(|o| super::nav::Outline {
                name: o.name.clone(),
                radius: o.radius,
                class: o.class,
                verts: o.verts.iter().map(|v| V2::new(e.pos.x + v.x * e.fwd.x + v.y * side.x, e.pos.y + v.x * e.fwd.y + v.y * side.y)).collect(),
            })
            .collect()
    }

    /// The building-ground flattening (0x53d190, once per building, on
    /// notify 7 of its extender 0x53d810 -> 0x54e8b0) of a building put
    /// down in play: [`flatten_under`], then the path network's terrain
    /// regions there are inserted again (`xNetwork::OnLandscapeChanged`).
    /// The changed samples are saved. [I: the land's drawn mesh is not
    /// changed.]
    pub fn flatten_ground(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let (changed, r, area, edits) = flatten_under_box(&mut self.terrain, &mut self.heightmap, self.land_mesh.as_mut(), e);
        clear_grass(self.grass.as_ref(), e, &mut self.rng);
        place_near(&mut self.ents, &self.terrain, id);
        // What a save keeps of the mesh path: the source samples written
        // and the vertices moved, also outside the copied box.
        if let (Some((samples, verts)), Some(mesh)) = (edits, &self.land_mesh) {
            for i in samples {
                self.land_src.insert(i as u32, self.heightmap.cells[i].height);
            }
            for v in verts {
                self.land_mesh_z.insert(v as u32, mesh.pos[v][2]);
            }
        }
        let (Some(_), Some(area)) = (r, area) else { return };
        for (i, h) in changed {
            self.land.insert(i as u32, h);
        }
        // Queued on every network, each running it at its next query
        // (0x100f8000; 0x100faa90 -> 0x100fa1c0) [O].
        self.nav.landscape_changed(area, &self.terrain, &self.nav_profile);
        self.cost_grid = self.terrain.cost_grid();
    }

    /// Put a building placed during play into the path network
    /// (`eZones::OnPnetInside` scene 0x10096db0 -> `xNetwork::InsertObstacle`
    /// 0x100fab60), replacing the obstacles it had.
    pub fn raise_obstacles(&mut self, id: Id) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        if !e.alive || e.kind != Kind::Building {
            return;
        }
        let old = std::mem::take(&mut e.obstacles);
        let level = e.upgrade.unwrap_or(0);
        self.nav.remove(&old);
        let actor = self.ents[&id].def.actor;
        let outlines = self.building_outlines(id, level);
        let new = self.nav.insert(&outlines, actor);
        self.ents.get_mut(&id).unwrap().obstacles = new;
    }

    /// The health-percent check of a building (`building::HpTracker`): the
    /// per-quant one of 0x549820 (`hit` zero) or the hit handler's 0x548fc0
    /// (`hit` from the attacker). When the percent moved, 0x542f80 builds
    /// the flying pieces' direction, which takes three synced draws unless
    /// the hit vector is non-zero (docs/gameplay.md §6.5; the game's
    /// single_03 makes 2,078 such triples in 221 s, rng-single_03-54328).
    /// The fire-threshold effect draws (0x71bcc0, one per effect node with
    /// variants at 25/50/75 %) are not made: the effect data is not modelled.
    ///
    /// A fall breaks pieces off (0x5485c0, [`World::building_piece_fall`]):
    /// the hit handler sorts them around the attacker's position (`point`),
    /// the per-quant check around the building's raised by 1000.
    pub(super) fn building_hp_update(&mut self, id: Id, hit: [f32; 3], point: Option<[f32; 3]>) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        if e.kind != Kind::Building || !e.alive || e.ruined.is_some() || !(e.max_hp > 0.0) {
            return;
        }
        let hp = m2_game::buildings::building::ValueBounds::bounded(e.hp, 0.0, e.max_hp);
        if e.hp_last.is_nan() {
            // [I] +0xc0 starts at the spawn percent: the game's load quant
            // makes no piece draws for the map's buildings.
            e.hp_last = m2_sim::num::st(hp.percent());
            return;
        }
        let mut t = m2_game::buildings::building::HpTracker { last: e.hp_last };
        let u = t.update(&hp, e.in_build, hit, false, &mut |_, _, _| {}, &mut self.rng);
        e.hp_last = t.last;
        match u.change {
            m2_game::buildings::building::HpChange::Falling => self.building_piece_fall(id, u.prev, u.percent, u.impulse, point),
            m2_game::buildings::building::HpChange::Rising => self.building_piece_rise(id, u.prev, u.percent),
            _ => {}
        }
    }

    /// The per-quant health check of every building (0x549820), in id order.
    pub(super) fn building_pieces(&mut self) {
        let ids: Vec<Id> = self.ents.values().filter(|e| e.kind == Kind::Building && e.alive && e.ruined.is_none()).map(|e| e.id).collect();
        let set = m2_game::buildings::consts::BuildingSettings::default();
        let delta = self.clock.delta as f32;
        // The pieces broken last quant: each one's eZones timer makes its
        // first poll's draw (scene 0x1001330a) [R fight13-38644: 8 at
        // 30709 after the 8 pieces of 30639]; [I] here, before the
        // buildings' checks.
        let now = self.now();
        let due = self.piece_zone_draws.iter().filter(|&&t| t < now).count();
        self.piece_zone_draws.retain(|&t| t >= now);
        for _ in 0..due {
            self.rng.next_raw();
        }
        // Broken pieces as rigid bodies, their rest test and its draw, bit
        // 8 raising dust (0x540f60 → 0x540100, 0x541356) [O]: `piecebody`.
        self.piece_bodies_quant();
        for id in ids {
            self.building_hp_update(id, [0.0; 3], None);
            // The brownie quant 0x4c9150 (from 0x549820): full health sets
            // the mood to 100, else it falls with the missing health. [I]
            // the visual state 5 that skips it is not modelled.
            if let Some(e) = self.ents.get_mut(&id).filter(|e| e.max_hp > 0.0) {
                let mut b = m2_game::buildings::building::Brownie::default();
                b.mood.value = e.mood;
                b.factor = e.mood_factor;
                b.quant(&m2_game::buildings::building::ValueBounds::bounded(e.hp, 0.0, e.max_hp), delta, 0, &set);
                e.mood = b.mood.value;
            }
        }
    }

    /// Buildings under construction reaching full health are complete.
    pub(super) fn construction(&mut self) {
        let done: Vec<Id> = self.ents.values().filter(|e| e.in_build && e.alive && e.hp >= e.max_hp).map(|e| e.id).collect();
        for id in done {
            let e = self.ents.get_mut(&id).unwrap();
            e.in_build = false;
            e.hp = e.max_hp;
            e.spawner_on = true;
            self.upgrade_built(id);
            self.events.push(Event::Built(id));
            // Event 0x6ad110 (0x544420 clears +0x74 and sends it): the
            // PopulationManager (0x4188b0) adds the building's
            // `population_points` (+0x138, an int) to its owner kingdom's
            // max [O].
            if let Some(k) = self.ents[&id].kingdom {
                let points = self.ents[&id].def.population_points;
                self.population.on_building_added(k as u32, points);
            }
            // Event 0x6ad110: the castles' jailers.
            self.jailer_built();
        }
    }

    /// A flag's default reward (kingdom `defflagcosts`).
    pub fn flag_cost(&self, kind: FlagKind) -> f32 {
        self.player.and_then(|k| self.kingdoms.list.get(k)).map_or(0.0, |k| k.flag_costs[kind as usize])
    }

    /// Place a flag for the player's kingdom (0x4d0db0 / 0x4d09a0): the
    /// treasury must hold the reward; attack flags go on an enemy, protect
    /// flags on a friend, one order per kingdom and target; fear and explore
    /// flags on explored land. The reward is withdrawn (AddOrder 0x598160).
    pub fn place_flag(&mut self, kind: FlagKind, pos: V2, target: Option<Id>, reward: f32) -> Option<Id> {
        let k = self.player?;
        if !self.flag_room(k) {
            return None;
        }
        let reward = reward.trunc();
        let money = self.treasury(Some(k));
        let ok = match kind {
            FlagKind::Attack | FlagKind::Protect => {
                let t = self.ents.get(&target?)?;
                let enemy = super::ai::at_war(self, Some(k), t.kingdom);
                let has = self.flags.iter().any(|f| f.target == target && f.kingdom == k);
                t.alive && m2_game::targets::flags::can_place_order(kind, money, reward, enemy, has)
            }
            _ => {
                let explored = !self.fog.as_ref().is_some_and(|f| f.fogged(k, pos.x, pos.y));
                m2_game::targets::flags::can_place_flag(kind, money, reward, self.fog.is_some(), explored)
            }
        };
        if !ok || money < reward {
            return None;
        }
        self.kingdoms.list[k].add(Treasure::Money, -reward).ok()?;
        let id = self.alloc_id();
        let pos = target.and_then(|t| self.ents.get(&t)).map_or(pos, |t| t.pos);
        let days = m2_game::targets::flags::OrderInfo::new(kind, reward, 0, k, &self.target_set).days;
        let target = if matches!(kind, FlagKind::Attack | FlagKind::Protect) { target } else { None };
        self.flags.push(Flag { id, kind, pos, target, reward, kingdom: k, days, heroes: Vec::new(), completed: false });
        Some(id)
    }

    /// IncreaseFlagRewardAction: raise a flag's prize by `by` (paid now).
    pub fn raise_flag(&mut self, flag: Id, by: f32) -> bool {
        let Some(i) = self.flags.iter().position(|f| f.id == flag) else { return false };
        let k = self.flags[i].kingdom;
        if self.treasury(Some(k)) < by || self.kingdoms.list[k].add(Treasure::Money, -by).is_err() {
            return false;
        }
        self.flags[i].reward += by;
        true
    }

    /// DeleteFlagAction: the flag goes; its prize stays spent [I].
    pub fn delete_flag(&mut self, flag: Id) -> bool {
        let n = self.flags.len();
        self.flags.retain(|f| f.id != flag);
        self.flags.len() != n
    }

    /// The flags on a dying entity (OrderFlag OnNotify 0x598620 -> 0x5984e0):
    /// the attack orders of every kingdom pool their prizes, add the gold
    /// taken from the target (unless it is a `tower_guard` building), and
    /// split it among the heroes present (`quest::present_heroes` with
    /// relation 1, enemies of the target). Every order on the entity goes,
    /// paid or not.
    pub(super) fn flag_target_died(&mut self, id: Id) {
        if !self.flags.iter().any(|f| f.target == Some(id)) {
            return;
        }
        let orders: Vec<Flag> = self.flags.iter().filter(|f| f.target == Some(id) && f.kind == FlagKind::Attack).cloned().collect();
        if !orders.is_empty() {
            let total = {
                let mut sum = 0.0f64;
                for o in &orders {
                    sum += m2_sim::num::trunc0(o.reward as f64) as f64;
                }
                m2_sim::num::st(sum)
            };
            let recipients = super::quest::present_heroes(self, id, 1);
            let tower_guard = self.ents.get(&id).is_some_and(|e| e.has_class("tower_guard"));
            let pct = self.ents.get(&id).map_or(0.0, |e| if e.def.grave_name { self.target_set.percent_treasures_for_die } else { 0.0 });
            let building = self.ents.get(&id).is_some_and(|e| e.kind == Kind::Building);
            // 0x597000 (unit cards, tax then personal, with the grave
            // percentage) or 0x5970f0 (building treasury, 0 %); taken only
            // when the pool is paid.
            let (t, d) = m2_game::targets::flags::gold_taken(self.purse(id), if building { 0.0 } else { pct });
            let unit_t = if building { 0.0 } else { t };
            let bldg_t = if building { t } else { 0.0 };
            let share = m2_game::targets::flags::attack_payout(total, recipients.len(), tower_guard, || unit_t, || bldg_t);
            if share.is_some() && !tower_guard {
                self.debit_purse(id, d);
            }
            if let Some(share) = share {
                for h in recipients {
                    self.give_money(h, share);
                }
            }
        }
        let gone: Vec<Id> = self.flags.iter().filter(|f| f.target == Some(id)).map(|f| f.id).collect();
        self.flags.retain(|f| f.target != Some(id));
        self.events.extend(gone.into_iter().map(super::Event::FlagGone));
    }
}

/// The Kingdom Bot's placer as a place-finder callback (KingdomAI +0x18,
/// vt 0x88bc44): an index no spawner executor list reaches.
pub const BOT_PLACER: usize = usize::MAX;

impl World {
    /// The Kingdom Bot's normal build branch (0x673e00 → 0x6852a0): a place
    /// search for `raw` around the seller (the castle's position, remoutness
    /// 5, queue B with the std generator, no turn) whose delivery builds it
    /// there ([`Self::bot_place_found`]) [O, exe-decomp 0x673e00, 0x6859b0,
    /// 0x684e00].
    pub fn bot_place(&mut self, seller: Id, raw: &str) -> bool {
        let Some(e) = self.ents.get(&seller) else { return false };
        let (origin, k) = ([e.pos.x, e.pos.y, e.z], e.kingdom);
        let mut finder = std::mem::take(&mut self.finder);
        let fs = self.finder_settings;
        let (mut rng, mut rng_std) = (self.rng, self.rng_std);
        let ok = {
            let mut sw = SpawnAdapter { w: self };
            let args = m2_game::buildings::spawn::finder::PlaceArgs {
                raw,
                origin,
                remoutness: 5.0,
                callback: m2_game::buildings::spawn::exec::ExecRef { owner: seller as _, global: false, index: BOT_PLACER },
                kingdom: super::spawn::kid(k),
                alt: true,
                rand_turn: 0.0,
            };
            finder.add(args, &fs, &mut rng, &mut rng_std, &mut sw)
        };
        self.rng = rng;
        self.rng_std = rng_std;
        self.finder = finder;
        ok
    }

    /// The placer callback 0x4a0b30 on a delivery: BuildingUserAction for
    /// the pick at the found point (or at the origin when the search ran
    /// out, as the finder delivers it), facing the seller [I: facing].
    pub(super) fn bot_place_found(&mut self, seller: Id, raw: &str, pos: [f32; 3]) {
        let Some(s) = self.ents.get(&seller).map(|e| e.pos) else { return };
        let (dx, dy) = (s.x - pos[0], s.y - pos[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let fwd = if l > 1e-6 { V2::new(dx / l, dy / l) } else { V2::new(0.0, 1.0) };
        // The delivery passed the finder's own test (0x684ca0) this quant,
        // and the callback 0x4a0b30 tests only cost <= treasury before the
        // buy action [O]; the port's footprint test (`can_place`) refused
        // every hunter and rogue guild delivery on 12_trade_posts, where the
        // game had hunter and rogue heroes from 39 s [R tp-27536].
        let fogged = self.fog.as_ref().zip(self.player).is_some_and(|(f, p)| f.fogged(p, pos[0], pos[1]));
        // A search that ran out delivers the origin (the castle) [I: refused].
        if fogged || l < 0.01 || self.build_here(seller, raw, V2::new(pos[0], pos[1]), fwd).is_none() {
            self.events.push(Event::Message(format!("cannot build {raw} there")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_suffixes() {
        assert_eq!(split_level("castle_2"), ("castle", Some(2)));
        assert_eq!(split_level("guild_warrior_1"), ("guild_warrior", Some(1)));
        assert_eq!(split_level("market"), ("market", None));
        assert_eq!(split_level("statue_x"), ("statue_x", None));
    }
}

/// Selection ids of the missions' building sites (`N@temple`,
/// `N@tradepost` zones): the selection is a zone (type 0x40 in the game),
/// not an entity; these ids stand above every entity id.
pub const ZONE_ID_BASE: Id = 0xF000_0000;

impl World {
    /// The `@` building sites, by name (their selection ids in this order).
    pub fn sites(&self) -> Vec<(&String, &super::Zone)> {
        let mut v: Vec<_> = self.zones.iter().filter(|(n, _)| n.contains('@')).collect();
        v.sort_by(|a, b| a.0.cmp(b.0));
        v
    }

    /// The site of a selection id.
    pub fn site(&self, id: Id) -> Option<(&String, &super::Zone)> {
        id.checked_sub(ZONE_ID_BASE).and_then(|i| self.sites().get(i as usize).copied())
    }

    /// The site under a ground point the player can see (0x43cf50: the
    /// zone's name has `@`).
    pub fn site_at(&self, p: V2) -> Option<Id> {
        if self.fog.as_ref().zip(self.player).is_some_and(|(f, k)| f.fogged(k, p.x, p.y)) {
            return None;
        }
        self.sites().iter().position(|(_, z)| (p.x - z.center.x).powi(2) + (p.y - z.center.y).powi(2) <= z.radius * z.radius).map(|i| ZONE_ID_BASE + i as Id)
    }

    /// The magnet cursor's site (0x575610 -> 0x43af20): the site under a
    /// ground point the player sees, dropped when a building stands in its
    /// circle, measured as 0x43af20 does: `sqrt(dx² + dy² + z²) < radius`
    /// with the building's own height `z` [O].
    pub fn hover_site(&self, p: V2) -> Option<Id> {
        let id = self.site_at(p)?;
        let (_, z) = self.site(id)?;
        let taken = self.ents.values().any(|e| e.kind == Kind::Building && ((e.pos.x - z.center.x).powi(2) + (e.pos.y - z.center.y).powi(2) + e.z * e.z).sqrt() < z.radius);
        (!taken).then_some(id)
    }

    /// The site's kind, the name after its last `@` (`temple`, `tradepost`).
    pub fn site_kind(&self, id: Id) -> Option<String> {
        self.site(id).map(|(n, _)| n.rsplit('@').next().unwrap_or("").to_ascii_lowercase())
    }

    /// A living building stands on the site [I].
    fn site_taken(&self, z: &super::Zone) -> bool {
        self.ents.values().any(|e| e.kind == Kind::Building && e.alive && e.kingdom.is_some() && (e.pos.x - z.center.x).powi(2) + (e.pos.y - z.center.y).powi(2) <= z.radius * z.radius)
    }

    /// CheckBuildInZoneAction (vt 0x8a99c8, execute 0x622090 → 0x602f70):
    /// for a selected site the player sees, a building the site takes
    /// (0x601790: the name after `@` is the building, `temple` or
    /// `tradepost`) is offered as the castle (0x63e810) offers it: hidden
    /// unless its shop sells it, active when 0x6018d0 lets the kingdom buy.
    /// A site already built on offers nothing [I].
    pub fn site_offer(&self, site: Id, raw: &str) -> OfferState {
        let (Some((_, z)), Some(kind)) = (self.site(site), self.site_kind(site)) else { return OfferState::HIDDEN };
        if self.fog.as_ref().zip(self.player).is_some_and(|(f, k)| f.fogged(k, z.center.x, z.center.y)) {
            return OfferState::HIDDEN;
        }
        if !(kind == raw.to_ascii_lowercase() || kind == "tradepost" || kind == "temple") {
            return OfferState::HIDDEN;
        }
        let Some(castle) = self.player_castle() else { return OfferState::HIDDEN };
        let st = self.build_offer(castle, raw);
        if st.offer == Offer::Active && self.site_taken(z) {
            return OfferState { offer: Offer::Inactive, ..st };
        }
        st
    }

    /// The player's castle (0x63e810).
    pub fn player_castle(&self) -> Option<Id> {
        let k = self.player?;
        self.ents.values().find(|e| e.kind == Kind::Building && e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| e.id)
    }
}

impl World {
    /// A map building upgraded past the level the map placed it at: the
    /// static scene's model is the old level, so it is drawn like a
    /// spawned building instead [I: the game rebuilds the entity's model
    /// on an upgrade].
    pub fn upgraded_map_building(&self, e: &super::Ent) -> bool {
        !e.spawned && e.kind == Kind::Building && e.alive && e.upgrade.unwrap_or(0) > self.map_upgrade.get(&e.id).copied().unwrap_or(0)
    }
}

/// The micropayment content filter of the build menus (0x484ae0, table
/// filled by 0x484c60: type 3 = `guild_ice_mage`, `guild_death_knight`):
/// a building in the table shows only when its shop state (0x7f56a0) is
/// 0x1013 or 0x9b7a and 0x485320 agrees [O]; any other building passes.
/// The states come from the install's micropayment licence store
/// (`resource/gameData/smp/majesty2.ks`, read by 0x46ff00, checked against
/// licence keys by 0x7f6770 / 0x7f9040). m2 does not decode that store: it
/// reads the states the player's own game computed, recorded by
/// `tools/oracle/record_hud.js` into `micropayment.txt` (lines `NAME STATE
/// SHOWN`, e.g. `guild_ice_mage 0x9b7a 1`), from `$M2NATIVE_MICROPAYMENT`
/// or next to m2's config file. Without the file every building of the
/// table stays hidden, as on an install with nothing bought [I]. This
/// install's record (run 58476): ice mage guild 0x9b7a shown, death knight
/// guild 0xfffe hidden [R].
pub const MICROPAYMENT_BUILDINGS: [&str; 2] = ["guild_ice_mage", "guild_death_knight"];

/// The table's type 1 (0x484c60): six spells and the smithy's tier-4
/// equipment, all invention commodities here (guild_mage magic_blizzard,
/// guild_marksman magic_aoe_burn, guild_elf magic_magic_rust, guild_dwarf
/// magic_range_weakness, guild_beastmaster magic_summon_beast, guild_priest
/// magic_mass_heal, smithy plate_4 / leather_4 / cloth_4 / bows_4 /
/// staffs_4 / swords_4 in the shipped shops). CommodityInvention's
/// visibility (vt+0x38, 0x444c50) asks 0x484ae0(invention name, 1) in game
/// (eScene +0x504) first: not allowed with the strict flag hides it [O].
/// Same states and the same rule without a recorded file as the buildings.
pub const STORE_INVENTIONS: [&str; 12] = [
    "magic_aoe_burn",
    "magic_mass_heal",
    "magic_summon_beast",
    "magic_blizzard",
    "magic_magic_rust",
    "magic_range_weakness",
    "swords_4",
    "staffs_4",
    "bows_4",
    "plate_4",
    "leather_4",
    "cloth_4",
];

/// One recorded line: building, shop state, the filter's result.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopState {
    pub name: String,
    pub state: u32,
    pub shown: bool,
}

/// `micropayment.txt`: `NAME STATE SHOWN` per line (`#` starts a comment);
/// SHOWN missing means the state decides (0x1013 or 0x9b7a).
pub fn parse_micropayment(text: &str) -> Vec<ShopState> {
    text.lines()
        .filter_map(|l| {
            let l = l.split('#').next()?.trim();
            let mut it = l.split_whitespace();
            let name = it.next()?.to_owned();
            let st = it.next()?;
            let state = st.strip_prefix("0x").map_or_else(|| st.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
            let shown = it.next().map_or(matches!(state, 0x1013 | 0x9b7a), |v| v == "1");
            Some(ShopState { name, state, shown })
        })
        .collect()
}

fn micropayment_states() -> Option<&'static [ShopState]> {
    static STATES: std::sync::OnceLock<Option<Vec<ShopState>>> = std::sync::OnceLock::new();
    STATES
        .get_or_init(|| {
            let path = std::env::var_os("M2NATIVE_MICROPAYMENT").map(std::path::PathBuf::from).or_else(|| {
                let env = m2_launch::locate::SearchEnv::from_process();
                m2_launch::config::Config::default_path(&env).and_then(|p| p.parent().map(|d| d.join("micropayment.txt")))
            })?;
            std::fs::read_to_string(path).ok().map(|t| parse_micropayment(&t))
        })
        .as_deref()
}

/// Whether building or invention `raw` passes the filter with these
/// recorded states (names of the two tables do not overlap).
pub fn micropayment_shown_in(states: Option<&[ShopState]>, raw: &str) -> bool {
    if !MICROPAYMENT_BUILDINGS.iter().chain(STORE_INVENTIONS.iter()).any(|b| b.eq_ignore_ascii_case(raw)) {
        return true;
    }
    states.and_then(|s| s.iter().find(|e| e.name.eq_ignore_ascii_case(raw))).is_some_and(|e| e.shown)
}

pub fn micropayment_shown(raw: &str) -> bool {
    micropayment_shown_in(micropayment_states(), raw)
}

/// A table entry the game takes by its state alone (0x7f56a0 is 0x9b7a or
/// 0x1013, no 0x485320): the shop missions of the single mission list
/// (0x608670) and the applied patches of a save (0x4df8a0) [O]. Recorded
/// `NAME STATE` lines decide; without one the entry is not bought.
pub fn store_state_allows_in(states: Option<&[ShopState]>, name: &str) -> bool {
    states.and_then(|s| s.iter().find(|e| e.name.eq_ignore_ascii_case(name))).is_some_and(|e| matches!(e.state, 0x1013 | 0x9b7a))
}

/// As [`store_state_allows_in`] with the player's file; without the file
/// every entry passes (the shop missions stay listed) [I: until the
/// install's own store is read].
pub fn store_state_allows(name: &str) -> bool {
    micropayment_states().is_none_or(|s| store_state_allows_in(Some(s), name))
}

/// The table's type 4 (0x484c60): the visual patches.
pub const STORE_PATCHES: [&str; 3] = ["alternative_castle", "evil_pack", "graft_pack"];

/// The store check of a saved game (0x4df8a0, run by 0x4dfc40 on the map
/// file, then on the mission file): a top-level `entity RAW ...` whose raw
/// the filter refuses (0x484ae0(raw, 3), e.g. a death knight guild not
/// bought), or an `applied_patch` of the `visual_patches_manager` that is
/// listed in type 4 (0x484bf0) with a state other than 0x9b7a / 0x1013,
/// refuses the load ("If you want load this saved game, please by " and
/// the entity raw, result -1) [O]. The recorded states stand in for the
/// licence store as in [`micropayment_shown_in`].
pub fn save_store_refusal_in(states: Option<&[ShopState]>, docs: &[&m2_sdl::Document]) -> Option<String> {
    for d in docs {
        for n in d.nodes() {
            if n.name == "entity" {
                if let Some(raw) = n.value(0).and_then(|v| v.as_str()).filter(|r| !micropayment_shown_in(states, r)) {
                    return Some(format!("If you want load this saved game, please by {raw}"));
                }
            } else if n.name == "visual_patches_manager" {
                for p in n.children().filter(|c| c.name == "applied_patch") {
                    let Some(name) = p.value(0).and_then(|v| v.as_str()) else { continue };
                    if !STORE_PATCHES.iter().any(|q| q.eq_ignore_ascii_case(name)) {
                        continue;
                    }
                    if !store_state_allows_in(states, name) {
                        return Some(format!("If you want load this saved game, please by {name}"));
                    }
                }
            }
        }
    }
    None
}

/// As [`save_store_refusal_in`] with the player's file; without the file
/// no save is refused [I: until the install's own store is read].
pub fn save_store_refusal(docs: &[&m2_sdl::Document]) -> Option<String> {
    micropayment_states().and_then(|s| save_store_refusal_in(Some(s), docs))
}

#[cfg(test)]
mod micropayment_tests {
    use super::*;
    #[test]
    fn recorded_states_decide_and_no_file_hides() {
        let rec = parse_micropayment("# run 58476\nguild_ice_mage 0x9b7a 1\nguild_death_knight 0xfffe 0\n");
        assert_eq!(rec.len(), 2);
        assert!(micropayment_shown_in(Some(&rec), "guild_ice_mage"));
        assert!(!micropayment_shown_in(Some(&rec), "guild_death_knight"));
        assert!(micropayment_shown_in(Some(&rec), "guild_warrior"));
        assert!(!micropayment_shown_in(None, "guild_ice_mage"));
        assert!(micropayment_shown_in(None, "guild_warrior"));
        assert!(parse_micropayment("guild_ice_mage 0x1013")[0].shown);
        // Type 1: the six spells and the tier-4 equipment.
        assert!(!micropayment_shown_in(None, "magic_blizzard"));
        assert!(!micropayment_shown_in(None, "Swords_4"));
        assert!(micropayment_shown_in(None, "swords_3"));
        assert!(micropayment_shown_in(None, "magic_lightning"));
        assert!(micropayment_shown_in(Some(&parse_micropayment("magic_blizzard 0x9b7a")), "magic_blizzard"));
    }

    #[test]
    fn saves_with_store_content_are_refused() {
        let doc = |t: &str| m2_sdl::parse(t.as_bytes()).unwrap();
        let rec = parse_micropayment("guild_ice_mage 0x9b7a 1\nguild_death_knight 0xfffe 0\nevil_pack 0x1013\n");
        let plain = doc("{entity castle 7 {x 1}}\n{entity guild_ice_mage 8}");
        assert_eq!(save_store_refusal_in(Some(&rec), &[&plain]), None);
        assert!(save_store_refusal_in(None, &[&plain]).is_some(), "no file: the ice mage guild is not bought");
        let dk = doc("{entity castle 7}\n{entity guild_death_knight 9}");
        assert_eq!(save_store_refusal_in(Some(&rec), &[&plain, &dk]).as_deref(), Some("If you want load this saved game, please by guild_death_knight"));
        let patch = doc("{visual_patches_manager {applied_patch evil_pack} {applied_patch some_mod}}");
        assert_eq!(save_store_refusal_in(Some(&rec), &[&patch]), None);
        assert!(save_store_refusal_in(None, &[&patch]).is_some());
        // The shop missions take the state alone.
        let maps = parse_micropayment("pp01/pp01 0x9b7a 0\npp03/pp03 0xfffe 1\n");
        assert!(store_state_allows_in(Some(&maps), "pp01/pp01"));
        assert!(!store_state_allows_in(Some(&maps), "pp03/pp03"));
        assert!(!store_state_allows_in(None, "pp05/pp05"));
    }
}

/// Gravity of the port's piece fall [I: the original's piece is an
/// eRigidBody of scene.dll's physics, not ported].
pub const PIECE_G: f32 = 9.81;

/// Milliseconds a broken piece takes to fall `drop` metres to the land
/// and rest (the renderer's fall, `models::fall_time`, is the same) [I].
pub fn piece_fall_ms(drop: f32) -> i64 {
    ((2.0 * drop.max(0.0) / PIECE_G).sqrt() * 1000.0) as i64
}

/// One piece of a building def, as its damage breaks it: the def, its
/// flags and the bone's position in the building model.
#[derive(Debug, Clone)]
pub struct SitePiece {
    pub def: String,
    pub flags: m2_world::pieces::PieceFlags,
    pub bone: [f32; 3],
}

/// A building's pieces as its falls and rises left them (saved).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PieceMemo {
    pub built: Vec<bool>,
    pub broken: Vec<bool>,
}

/// A building def's pieces (its `structure` places in order) and what
/// decides which are drawn.
#[derive(Debug, Clone)]
pub struct PieceSite {
    pub has_static: bool,
    pub upgrades: bool,
    pub health: bool,
    pub pieces: Vec<SitePiece>,
}

impl World {
    /// A building def's pieces (cached): the `structure` places with their
    /// bones in the building's model and their defs' `BuildingPiece` keys
    /// (the map's per-piece blocks are not read [I]).
    pub(super) fn piece_site(&mut self, name: &str) -> Option<Rc<PieceSite>> {
        let key = name.to_ascii_lowercase();
        if let Some(s) = self.piece_sites.get(&key) {
            return s.clone();
        }
        let vfs = self.vfs.clone();
        let site = (|| {
            let path = self.defs.def_path(&key)?;
            let info = m2_render::scene::DefInfo::load(&vfs, Some(&path));
            let b = info.building?;
            let bdef = self.defs.get(&vfs, &key)?;
            let mut pieces = Vec::new();
            for (bone, piece) in &b.places {
                let Some(m) = bdef.bones.get(&bone.to_ascii_lowercase()) else { continue };
                let pname = piece.to_ascii_lowercase();
                let Some(ppath) = self.defs.def_path(&pname) else { continue };
                let pinfo = m2_render::scene::DefInfo::load(&vfs, Some(&ppath));
                let keys = pinfo.piece.map(|p| p.keys).unwrap_or_default();
                pieces.push(SitePiece { flags: m2_world::pieces::PieceFlags::new(&pname, keys), def: pname, bone: m.pos });
            }
            Some(Rc::new(PieceSite { has_static: b.has_static, upgrades: b.upgrades, health: b.health, pieces }))
        })();
        self.piece_sites.insert(key, site.clone());
        site
    }

    /// Health falling from `last` to `pct` (0x5485c0) [O]: of the intact,
    /// built, breakable pieces, `intact_kept(last) - intact_kept(pct)`
    /// break, nearest to `point` first (none: the building's position
    /// raised by 1000). Each goes to 0x53fdb0: a piece not shown is
    /// deleted; a shown one starts its physics (flag 0x20000), whose
    /// rigid body samples 16 random points in each of its model's volumes
    /// once per model (as a felled tree's trunk) [R fight13-38644: 432
    /// traceable draws at 30639 for 8 pieces of peasant_house1 with 9
    /// boxes]; its zone timer polls in the next quant. [I] The pieces'
    /// state is taken from the building's health and stage (all
    /// built, as the renderer starts them) until its first fall, then kept
    /// ([`PieceMemo`]). Each broken piece then falls as a rigid body
    /// ([`super::piecebody`]) until its rest test and draw (0x540f60).
    pub(super) fn building_piece_fall(&mut self, id: Id, last: f32, pct: f32, hit: [f32; 3], point: Option<[f32; 3]>) {
        use m2_world::pieces::{self, BuildingState};
        let Some(e) = self.ents.get(&id) else { return };
        let (name, pos, z, fwd, upgrade, from, in_build, scale) = (e.def.name.clone(), e.pos, e.z, e.fwd, e.upgrade.unwrap_or(0) as i32, e.site.unwrap_or(100.0), e.in_build, e.def.scale);
        let Some(site) = self.piece_site(&name) else { return };
        // The piece's world position: the bone's, turned and scaled with
        // the building [R fight13-38644: with it the eight pieces nearest
        // the ogre are the eight the game breaks, in its draw order].
        let f = {
            let l = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
            if l > 0.0 { [fwd.x / l, fwd.y / l] } else { [1.0, 0.0] }
        };
        let world = |b: [f32; 3]| {
            let (x, y, zz) = (b[0] * scale, b[1] * scale, b[2] * scale);
            [pos.x + f[0] * x - f[1] * y, pos.y + f[1] * x + f[0] * y, z + zz]
        };
        let mut parts = self.piece_parts(id, &site, upgrade, from, last, in_build, &world);
        let top = [pos.x, pos.y, z + 1000.0];
        let before: Vec<bool> = parts.iter().map(|p| p.flags.broken).collect();
        let shown_flags: Vec<_> = parts.iter().map(|p| p.flags).collect();
        let point = point.unwrap_or(top);
        let standing: Vec<bool> = parts.iter().map(|p| p.flags.built && !p.flags.broken).collect();
        self.note_piece_overlaps(id, &standing);
        pieces::fall(&mut parts, upgrade, last, pct, point, &mut -1.0);
        let mut broke: Vec<usize> = (0..parts.len()).filter(|&i| parts[i].flags.broken && !before[i]).collect();
        broke.sort_by(|&a, &b| {
            if pieces::breaks_before(&parts[a], &parts[b], point) {
                std::cmp::Ordering::Less
            } else if pieces::breaks_before(&parts[b], &parts[a], point) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        self.piece_memo.insert(id, PieceMemo { built: parts.iter().map(|p| p.flags.built).collect(), broken: parts.iter().map(|p| p.flags.broken).collect() });
        let mut state = BuildingState::first_quant(site.upgrades, site.health, site.has_static, upgrade, 100.0);
        state.set_health(pct as f64);
        for i in broke {
            if !pieces::drawn(&state, &shown_flags[i]) {
                continue;
            }
            let p = &site.pieces[i];
            // The body's inputs: the first piece of a def to simulate draws
            // its volumes' 16 random points each (UpdateBody, once per
            // model) [R fight13-38644: 432 draws for 8 pieces with 9
            // boxes]; a def a save before 51 sampled draws them privately.
            let first = self.pieces_sampled.insert(p.def.clone());
            if !self.piece_mass.contains_key(&p.def) {
                let path = self.defs.def_path(&p.def);
                let vfs = self.vfs.clone();
                let mut own = m2_sim::num::Lcg::new(0x5eed_0f51);
                let mut poly = m2_sim::num::Lcg::new(0x9017_0f51);
                let rng = &mut self.rng;
                let m = path.and_then(|path| {
                    if first {
                        super::piecebody::piece_mass(&vfs, &path, scale, || rng.next_raw(), || poly.next_raw())
                    } else {
                        super::piecebody::piece_mass(&vfs, &path, scale, || own.next_raw(), || poly.next_raw())
                    }
                });
                if let Some(m) = m {
                    self.piece_mass.insert(p.def.clone(), m);
                }
            }
            let now = self.now();
            self.piece_zone_draws.push(now);
            let at = world(p.bone);
            let mm = [f[0] * scale, f[1] * scale, 0.0, -f[1] * scale, f[0] * scale, 0.0, 0.0, 0.0, scale, at[0], at[1], at[2]];
            // 0x542f80: the direction (`hit`, already unit) times the fall's
            // factor [O, R av2i].
            let j = m2_game::buildings::building::piece_impulse(hit, last, pct);
            let delta = self.clock.delta as f32;
            // UpdateBody's centre and inertia for this instance, from the
            // def's random points (no draws) [R av2j].
            let path = self.defs.def_path(&p.def);
            let body = self.piece_mass.get(&p.def).map(|m| {
                let at = path.as_deref().and_then(|path| super::piecebody::piece_mass_at(&self.vfs, path, m, scale, mm));
                match at {
                    Some(at) => super::piecebody::break_body(&super::piecebody::PieceMass { com: at.com, inertia: at.inertia, ..m.clone() }, mm, j, Some(point), delta),
                    None => super::piecebody::break_body(m, mm, j, Some(point), delta),
                }
            });
            let ground = world([p.bone[0], p.bone[1], 0.0]);
            self.piece_bodies.push(match body {
                Some(b) => super::piecebody::PieceBody { owner: id as u64, index: i as u32, def: p.def.clone(), body: Some(b), broke: now, start: mm, flips: [0; 6], until: [0; 6], rested: None, rest_at: None, at, swept: false },
                // No model: the straight fall.
                None => super::piecebody::PieceBody { owner: id as u64, index: i as u32, ..super::piecebody::PieceBody::legacy(now + piece_fall_ms(p.bone[2] * scale), ground) },
            });
        }
    }

    /// The building's pieces before a change: as kept since its first fall,
    /// or as the renderer starts them (the levels below the upgrade built,
    /// the rise from the start health to `last` built, scaffolds gone once
    /// complete) [I].
    fn piece_parts(&self, id: Id, site: &PieceSite, upgrade: i32, from: f32, last: f32, in_build: bool, world: &dyn Fn([f32; 3]) -> [f32; 3]) -> Vec<m2_world::pieces::Part> {
        use m2_world::pieces::{self, Part};
        let mut parts: Vec<Part> = site
            .pieces
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut flags = p.flags;
                if flags.level < upgrade {
                    flags.built = true;
                }
                Part { flags, id: i as u32, pos: world(p.bone) }
            })
            .collect();
        match self.piece_memo.get(&id) {
            Some(m) if m.built.len() == parts.len() => {
                for (i, p) in parts.iter_mut().enumerate() {
                    p.flags.built = m.built[i];
                    p.flags.broken = m.broken[i];
                }
            }
            _ => {
                let start = if in_build { from.min(last) } else { super::build::START_HEALTH * 100.0 };
                pieces::rise(&mut parts, upgrade, start, if in_build { last } else { 100.0 }, &mut -1.0);
                if !in_build {
                    pieces::complete(&mut parts, upgrade);
                }
            }
        }
        parts
    }

    /// Health rising again after a fall (0x547a30): the broken pieces are
    /// rebuilt in build order, kept for the next fall [I: the price is
    /// recomputed each rise, the game keeps it between rises].
    pub(super) fn building_piece_rise(&mut self, id: Id, last: f32, pct: f32) {
        let Some(m) = self.piece_memo.get(&id).cloned() else { return };
        let Some(e) = self.ents.get(&id) else { return };
        let name = e.def.name.clone();
        let upgrade = e.upgrade.unwrap_or(0) as i32;
        let Some(site) = self.piece_site(&name) else { return };
        if m.built.len() != site.pieces.len() {
            return;
        }
        let mut parts: Vec<m2_world::pieces::Part> = site
            .pieces
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut flags = p.flags;
                flags.built = m.built[i];
                flags.broken = m.broken[i];
                m2_world::pieces::Part { flags, id: i as u32, pos: p.bone }
            })
            .collect();
        m2_world::pieces::rise(&mut parts, upgrade, last, pct, &mut -1.0);
        self.piece_memo.insert(id, PieceMemo { built: parts.iter().map(|p| p.flags.built).collect(), broken: parts.iter().map(|p| p.flags.broken).collect() });
        let standing: Vec<bool> = parts.iter().map(|p| p.flags.built && !p.flags.broken).collect();
        self.note_piece_overlaps(id, &standing);
    }
}
