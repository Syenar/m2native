//! The entities' own areas in the scene's main storage (`xSpatial`
//! MainStorage, m2_sim::storage), which the avoidance query reads.
//!
//! [O] An entity with a `zones` extender keeps one area whose box is the
//! bounds of its model volumes' boundary points through its world matrix
//! (eZones::ConstructBoundary 0x100978f0 → `xEntity::GetBoundaryPoints`
//! 0x10091ce0, `xGeometry::Xform` and `CalculateBox3`). With no points the
//! box keeps its zero size at the entity's position [R storage13-22816].
//! A building piece's matrix is its owner's bone frame (render `Placement`,
//! eLinker::UpdatePosition 0x1008b9f0).
//!
//! The map's scenery is taken as it loads. A building piece of the map
//! stays while its owning building is alive; a building's own area follows
//! the building (a destroyed one leaves, one put down in play joins) [I: the
//! pieces of a building put down in play are not added]. A unit's box is its
//! bind-pose points through its current place and facing [I: the game's
//! follow its animation].
//!
//! Categories: every area widens its leaf's box whatever its category
//! (FUN_1010a5d0 unites all of a leaf's areas); the query's mask (1) only
//! picks which areas of a kept leaf come back, and every unit's area has
//! bit 1 (category 3) [O; R storage13-22816], so the categories do not
//! change which units the avoidance gets.

use std::collections::HashMap;

use m2_world::{Instances, Matrix34};

use super::defs::{DefData, Defs};

/// The scale the loader gives a map entity's matrix: the map's `scale`
/// relative to the def's (the def's own is in the model-space points).
fn relative(e: &m2_world::Entity, d: &DefData) -> m2_world::Entity {
    let mut e = e.clone();
    e.scale = if e.scale_given { e.scale / d.scale.max(1e-6) } else { 1.0 };
    e
}

/// The bounds (min x, min y, max x, max y) through `m` of the box of `pts`
/// (the entity's points in its own frame), or the matrix's position with
/// no points: the game boxes the points first and then moves the box's
/// eight corners [R storage13b-29400: a rotated cylinder piece and the
/// trees, whose boxes the points themselves miss by up to 5 cm].
pub fn bounds(pts: &[[f32; 3]], m: &Matrix34) -> [f32; 4] {
    if pts.is_empty() {
        return [m.pos[0], m.pos[1], m.pos[0], m.pos[1]];
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for i in 0..8 {
        let w = m.transform([if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]);
        b = [b[0].min(w[0]), b[1].min(w[1]), b[2].max(w[0]), b[3].max(w[1])];
    }
    b
}

/// One area of a map entity that is not a unit.
#[derive(Debug, Clone, Copy)]
pub struct StaticArea {
    /// The map id of the entity itself.
    pub id: i64,
    /// The building a piece belongs to (the top of its links), if any.
    pub owner: Option<i64>,
    /// min x, min y, max x, max y.
    pub b: [f32; 4],
    /// One of the entity's obb2 zone areas (category 0, [`obb_box`]), not
    /// its volumes' boundary.
    pub obb: bool,
    /// The entity is a world entity of the port's (a building): the area
    /// stays while it lives.
    pub ent: bool,
}

/// `Xform(eObb2, Matrix34)` (geometry.dll 0x10016fe0 export): the centre
/// through `m`, the axis the direction from it to `c + axis * ex` there and
/// the extents the distances to that point and to `c + (ay, -ax) * ey`;
/// then its storage box, `eConstructBox3xB<eObb2>` (0x10001df0 ->
/// `Construct(eBoxGeneric<Vec2>, eObb2)` 0x10014130): the box of the
/// centre and the four vertices (`GetVertices` 0x10017440: c +- a ex +-
/// (ay, -ax) ey) [O, REA decompiles].
pub fn obb_box(o: &[f32; 6], m: &Matrix34) -> [f32; 4] {
    let t = |x: f32, y: f32| {
        let p = m.transform([x, y, 0.0]);
        (p[0], p[1])
    };
    let (c, a, e) = ((o[0], o[1]), (o[2], o[3]), (o[4], o[5]));
    let w = t(c.0, c.1);
    let u = t(c.0 + a.0 * e.0, c.1 + a.1 * e.0);
    let v = t(c.0 + a.1 * e.1, c.1 - a.0 * e.1);
    let (dx, dy) = (u.0 - w.0, u.1 - w.1);
    let l = (dx * dx + dy * dy).sqrt();
    let (ax, ay) = if l * l <= 1e-5 { (1.0, 0.0) } else { (dx / l, dy / l) };
    let ey = ((v.0 - w.0).powi(2) + (v.1 - w.1).powi(2)).sqrt();
    let (fx, fy, gx, gy) = (ax * l, ay * l, ay * ey, -ax * ey);
    let mut b = [w.0, w.1, w.0, w.1];
    for (px, py) in [(w.0 + fx + gx, w.1 + fy + gy), (w.0 + fx - gx, w.1 + fy - gy), (w.0 - fx - gx, w.1 - fy - gy), (w.0 - fx + gx, w.1 - fy + gy)] {
        b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
    }
    b
}

/// The world matrix of a map entity placed by its own position (not a
/// piece), as [`static_areas`] gives it.
pub fn placed(e: &m2_world::Entity, d: &DefData, ground: &dyn Fn(f32, f32, Option<&str>) -> f32) -> Option<Matrix34> {
    let [x, y] = e.xy?;
    Some(relative(e, d).matrix(ground(x, y, e.constrain.as_deref())))
}

/// The areas of the map's entities that are not units.
pub fn static_areas(all: &Instances, defs: &mut Defs, vfs: &m2_vfs::Vfs, ground: &dyn Fn(f32, f32, Option<&str>) -> f32) -> Vec<StaticArea> {
    let by_id: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| e.id.map(|id| (id, i))).collect();
    let link_of: HashMap<i64, &m2_world::Link> = all.links.iter().map(|l| (l.child, l)).collect();
    let mut world: Vec<Option<Option<Matrix34>>> = vec![None; all.entities.len()];
    // The model-space world matrix (def scale outside it) of entity i.
    fn resolve(
        i: usize,
        depth: u32,
        all: &Instances,
        defs: &mut Defs,
        vfs: &m2_vfs::Vfs,
        by_id: &HashMap<i64, usize>,
        link_of: &HashMap<i64, &m2_world::Link>,
        world: &mut Vec<Option<Option<Matrix34>>>,
        ground: &dyn Fn(f32, f32, Option<&str>) -> f32,
    ) -> Option<Matrix34> {
        if let Some(w) = world[i] {
            return w;
        }
        let e = &all.entities[i];
        let d = defs.get(vfs, &e.def)?;
        let er = relative(e, &d);
        let link = e.id.and_then(|id| link_of.get(&id)).copied();
        let w = match (link, e.xy) {
            (Some(l), _) if depth < 16 => {
                let p = *by_id.get(&l.parent)?;
                let pw = resolve(p, depth + 1, all, defs, vfs, by_id, link_of, world, ground)?;
                let pd = defs.get(vfs, &all.entities[p].def)?;
                let bone = pd.bones.get(&l.bone.to_ascii_lowercase()).copied().unwrap_or(Matrix34::IDENTITY);
                let k = pd.scale;
                let ks = Matrix34 { rows: [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], pos: [0.0; 3] };
                const MIRROR: Matrix34 = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };
                Some(er.matrix(0.0).then(&MIRROR).then(&bone).then(&ks).then(&pw))
            }
            (_, Some([x, y])) => Some(er.matrix(ground(x, y, e.constrain.as_deref()))),
            _ => None,
        };
        world[i] = Some(w);
        w
    }
    let mut out = Vec::new();
    for i in 0..all.entities.len() {
        let Some(d) = defs.get(vfs, &all.entities[i].def) else { continue };
        if !d.has_zones || d.is_unit() {
            continue;
        }
        if let Some(m) = resolve(i, 0, all, defs, vfs, &by_id, &link_of, &mut world, ground) {
            let id = all.entities[i].id.unwrap_or(-1);
            let mut owner = None;
            let mut at = id;
            for _ in 0..16 {
                let Some(l) = link_of.get(&at) else { break };
                owner = Some(l.parent);
                at = l.parent;
            }
            out.push(StaticArea { id, owner, b: bounds(&d.boundary.borrow(), &m), obb: false, ent: false });
            // The model's obb2 areas, or a buildground dummy's own
            // (`m2_world::Entity::build_ground`, model space unscaled).
            let k = d.scale;
            let own = all.entities[i].build_ground.map(|g| vec![[g[0] * k, g[1] * k, g[4], g[5], g[2] * k, g[3] * k]]);
            for o in own.as_ref().unwrap_or(&d.zone_obbs) {
                out.push(StaticArea { id, owner, b: obb_box(o, &m), obb: true, ent: false });
            }
        }
    }
    out
}
