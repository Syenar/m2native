//! The selection marker under the selected unit or building. The game
//! spawns an entity for it (docs/hud.md "Selection marker"): a unit gets
//! `selection_unit` (0x476a30), a ground decal sprite
//! (`entity/utilities/selection_unit/selection_unit.def`); a building gets
//! `selection_building` (0x476800), sized to the building's
//! `selection_area` zone. The texture variant follows the diplomacy of the
//! selection (0x476710 / 0x476790, `eTexModder::Single`): `#neutral` for
//! relation 0, `#enemy` for 1, the plain texture for allies and own.
//!
//! The unit decal is laid on the ground as a small grid that follows the
//! land height, in the ground-decal layer, unlit and alpha blended (the
//! def's `{Blend blend}` and full luminosity), its size the game's sprite
//! rule (`DecalDef::quad`). The building marker is the
//! `selection_building` mesh (material `{blend blend}`), scaled per axis to
//! the model's `selection_area` zone, else its `build_area` (0x476800:
//! scale = 2 * extent / the marker mesh's size, placed at the zone's
//! centre in the building's frame; twice the def's radius when neither
//! exists), its texture swapped for the relation's variant.

use std::collections::HashMap;

use m2_render::decal::DecalDef;
use m2_render::gpu::Dynamic;
use m2_render::material::Blend;
use m2_render::scene::{flags, Cull, Draw, DrawMaterial, Layer};
use m2_render::{Renderer, Vertex};
use m2_vfs::Vfs;

use crate::world::{Id, World};

const UNIT_DEF: &str = "entity/utilities/selection_unit/selection_unit.def";
const BUILDING_DIR: &str = "entity/utilities/selection_building";

/// Cells along each side of the grid laid on the land.
const GRID: usize = 8;

#[derive(Default)]
pub struct Marker {
    decal: Option<Option<DecalDef>>,
    /// Renderer texture and size by file.
    tex: HashMap<String, Option<(usize, [u32; 2])>>,
    /// The building marker's mesh.
    building: Option<Option<m2_render::Scene>>,
}

/// The texture variant of a relation (`eTexModder::Single` tag).
pub fn variant(relation: u8) -> &'static str {
    match relation {
        0 => "#neutral",
        1 => "#enemy",
        _ => "",
    }
}

impl Marker {
    fn texture(&mut self, vfs: &Vfs, r: &mut Renderer, path: &str) -> Option<(usize, [u32; 2])> {
        if !self.tex.contains_key(path) {
            let t = vfs.read(path).ok().and_then(|d| m2_render::texture::decode_dds(path, &d).ok()).map(|t| {
                let size = [t.width, t.height];
                (r.add_texture(&t), size)
            });
            self.tex.insert(path.to_owned(), t);
        }
        self.tex.get(path).copied().flatten()
    }

    /// Add the marker of `sel` to the frame's geometry.
    pub fn build(&mut self, vfs: &Vfs, r: &mut Renderer, w: &World, sel: Option<Id>, d: &mut Dynamic) {
        let Some(e) = sel.and_then(|s| w.ents.get(&s)) else { return };
        if !e.alive || !e.visible() || !w.seen(e) || e.inside.is_some() {
            return;
        }
        let rel = crate::world::quest::relation(w, w.player, e.kingdom);
        let v = variant(rel);
        if !e.is_unit() {
            self.building_marker(vfs, r, e, v, d);
            return;
        }
        let dd = self.decal.get_or_insert_with(|| m2_render::decal::from_def(vfs, UNIT_DEF)).clone();
        let Some(dd) = dd else { return };
        // The def's texture, resolved to its file (`.../selection_unit.dds`).
        let path = format!("{}{v}.dds", dd.texture.trim_end_matches(".dds"));
        let Some((tex, size)) = self.texture(vfs, r, &path) else { return };
        let owner = m2_world::Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };
        let half = dd.quad(&owner, size).map_or(1.0, |q| q.iter().map(|c| c[0].abs().max(c[1].abs())).fold(0.0f32, f32::max));
        let (cx, cy) = (e.pos.x, e.pos.y);
        let base = d.vertices.len() as u32;
        let first = d.indices.len() as u32;
        for j in 0..=GRID {
            for i in 0..=GRID {
                let (u, t) = (i as f32 / GRID as f32, j as f32 / GRID as f32);
                let (x, y) = (cx - half + 2.0 * half * u, cy - half + 2.0 * half * t);
                let z = w.ground(m2_sim::loco::V2::new(x, y)) + 0.05;
                d.vertices.push(Vertex { pos: [x, y, z], normal: [0.0, 0.0, 1.0], uv: [u, 1.0 - t], uv1: [u, 1.0 - t], color: [1.0; 4], tangent: [1.0, 0.0, 0.0, 1.0] });
            }
        }
        let n = (GRID + 1) as u32;
        for j in 0..GRID as u32 {
            for i in 0..GRID as u32 {
                let a = base + j * n + i;
                d.indices.extend([a, a + 1, a + n + 1, a, a + n + 1, a + n]);
            }
        }
        let mut m = DrawMaterial::simple(Some(tex));
        m.set_blend(Blend::Blend, 0);
        m.luminosity = [1.0, 1.0, 1.0, 1.0];
        m.flags |= flags::VCOLOR | flags::FOGMAP;
        let count = (GRID * GRID * 6) as u32;
        d.draws.push(Draw { first_index: first, index_count: count, layer: Layer::GroundDecal, cull: Cull::None, material: m, center: [cx, cy, e.z] });
    }

    /// The `selection_building` mesh under a building.
    fn building_marker(&mut self, vfs: &Vfs, r: &mut Renderer, e: &crate::world::Ent, v: &str, d: &mut Dynamic) {
        let scene = self.building.get_or_insert_with(|| {
            let opts = m2_render::LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() };
            m2_render::load(vfs, BUILDING_DIR, None, &opts).ok().filter(|s| !s.indices.is_empty())
        });
        let Some(scene) = scene.as_ref() else { return };
        let (sw, sh) = ((scene.max.x - scene.min.x).max(0.01), (scene.max.y - scene.min.y).max(0.01));
        // The zone box in the building's frame (fwd, side) [I: the obb's
        // axis is left out, as the shipped zones carry `{rotate}`].
        let (cx, cy, kx, ky) = match e.def.select_area {
            Some([cx, cy, ex, ey]) => (cx, cy, 2.0 * ex / sw, 2.0 * ey / sh),
            None => {
                let k = 2.0 * e.def.radius.max(1.0) / sw.max(sh);
                (0.0, 0.0, k, k)
            }
        };
        let (f, s) = ((e.fwd.x, e.fwd.y), (-e.fwd.y, e.fwd.x));
        let at = [e.pos.x + cx * f.0 + cy * s.0, e.pos.y + cx * f.1 + cy * s.1, e.z + 0.05];
        let k = (kx + ky) * 0.5;
        let (verts, idx, draws) = (scene.vertices.clone(), scene.indices.clone(), scene.draws.clone());
        let Some((tex, _)) = self.texture(vfs, r, &format!("{BUILDING_DIR}/select_building{v}.dds")) else { return };
        let base = d.vertices.len() as u32;
        let first = d.indices.len() as u32;
        for mut o in verts {
            let (x, y) = (o.pos[0] * kx, o.pos[1] * ky);
            o.pos = [at[0] + x * f.0 + y * s.0, at[1] + x * f.1 + y * s.1, o.pos[2] * k + at[2]];
            d.vertices.push(o);
        }
        d.indices.extend(idx.iter().map(|i| i + base));
        for dr in draws {
            let mut nd = dr.clone();
            nd.first_index += first;
            nd.material.textures = [Some(tex), None, None];
            nd.material.flags &= !flags::LIT;
            nd.center = [at[0], at[1], at[2]];
            d.draws.push(nd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_follow_the_relation() {
        assert_eq!(variant(0), "#neutral");
        assert_eq!(variant(1), "#enemy");
        assert_eq!(variant(2), "");
        assert_eq!(variant(3), "");
    }

    const UNIT_DIR: &str = "entity/utilities/selection_unit";

    #[test]
    fn install_unit_decal_reads() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let dd = m2_render::decal::from_def(&vfs, UNIT_DEF).expect("selection_unit decal");
        assert_eq!(dd.texture.to_ascii_lowercase(), format!("{UNIT_DIR}/selection_unit.dds"));
        for v in ["", "#enemy", "#neutral"] {
            assert!(vfs.exists(&format!("{UNIT_DIR}/selection_unit{v}.dds")));
            assert!(vfs.exists(&format!("{BUILDING_DIR}/select_building{v}.dds")));
        }
    }

    /// The castle has no `selection_area`: its `build_area` box sizes the
    /// marker; place_tradepost's own `selection_area` wins.
    #[test]
    fn install_select_area() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut defs = crate::world::defs::Defs::new(&vfs);
        let castle = defs.get(&vfs, "castle").unwrap();
        let [cx, cy, ex, ey] = castle.select_area.unwrap();
        // build_area {center 2.2 1.5} {extent 12.5 13} at the def's scale 0.6.
        assert!((cx - 1.32).abs() < 1e-3 && (cy - 0.9).abs() < 1e-3 && (ex - 7.5).abs() < 1e-3 && (ey - 7.8).abs() < 1e-3, "{:?}", castle.select_area);
        let marker = defs.get(&vfs, "place_tradepost").unwrap();
        let [_, _, ex, _] = marker.select_area.unwrap();
        assert!((ex - 3.0 * 1.4).abs() < 0.01 || (ex - 3.0).abs() < 0.01, "{ex}");
    }
}
