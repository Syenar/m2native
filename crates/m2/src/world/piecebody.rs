//! Broken building pieces as scene.dll rigid bodies: the piece extender
//! (Majesty2.exe 0x540f60) with its `eSimulatorRigidBody` (scene.dll), in
//! place of the straight fall the port used to time.
//!
//! * The body (UpdateBody 0x100751b0, [`m2_game::buildings::pieces`]): the
//!   def's mass, the centre and inertia from the model volumes' 16 random
//!   points each, drawn from the synced generator the first time a piece
//!   of that def simulates (once per model: the points stay on the shape)
//!   [R av2h: object10 bit for bit]; gravity -9.81, linear damping 0
//!   (0x53fdb0 after the impulse), angular 2 [R av2h `g`].
//! * The break (0x53fdb0 → xEntity::ImpulsiveForce 0x1005d580): the hit's
//!   impulse at the piece's position plus the unit vector towards the hit
//!   point; when the spin it would give passes a quarter turn a step
//!   (`0.25 / delta · 2π`) only that share goes at the point, the rest
//!   through the centre [O].
//! * Each quant, piece by piece: its collisions (eZones::QuantBefore
//!   0x10097680 -> Collide 0x10054760), the pair's first side the area
//!   with the lower storage slot (the pair word is (high << 15) | low,
//!   0x1010c230 / 0x1010d600 [O]): every later piece and every standing
//!   piece of the houses the pieces broke from whose volumes intersect
//!   its own make a contact (`piece_contacts`: traceable.dll's GJK and
//!   penetration through [`m2_sim::solid`], friction 0; a standing piece
//!   is a contact without a second body [R av2k-56988: `ct` rows with no
//!   second body after a `col` hit on a `pr` partner of the same house]);
//!   then its boundary points under the land make ground contacts
//!   (SimulateBody 0x10075eb0, `rigid::ground_contacts`) with the land's
//!   and the volume's materials [R av2k: each body's `pr` rows, then its
//!   `sb`]; the contact quant solves them (0x10071210), every body
//!   integrates (0x10073430).
//! * The rest test (0x540f60 → 0x540100 for the velocity's and the spin's
//!   six components): a component above 0.05 whose sign flips more than 3
//!   times, each flip within 0.05 s of the last; then one synced draw
//!   (0x541356), bit 8 ending the simulation and the piece (0x5400a0:
//!   opacity 0, no wait) and raising `building_broken_parts` dust [O];
//!   without it the body simulates on through its fade.
//! * Rested or not, the piece waits 8 s from the break (0x53fdb0 sets
//!   +0x90 to now + 8 s), fades by delta/6 a quant and is deleted at 0
//!   (0x540f60) [O]: [`WAIT_MS`], [`FADE_MS`].
//!
//! Run av2i-45456 (13_giant_ogre, record_rigid.js `brk`/`imp`/`pend`) [R]:
//! every SimulationEnd came from the rest draw (return 0x541389, opacity
//! still 1), none from the height test (exe 0x00a0b84c is 200.0, the
//! pieces stay near z 6), so that test is left out; 45 of 86 rests had
//! bit 8; a def's mass and inertia are the same for its pieces on two
//! houses turned differently (to the last bits), as the per-def cache
//! has it; the pieces' points are drawn once per def (48 draws a box on a
//! def's first break, none after).
//!
//! The impulse is 0x542f80's: the hit direction (0x548fc0 reads the
//! attacker's +0x30, its matrix's first row) made unit, times
//! `(d^0.33 + 1) * 256` for a fall of d percent
//! (`m2_game::buildings::building::piece_impulse`) [O, R av2i: 1303.17 and
//! 1029.92 for the ogre's 500 damage on a 700 hp house and the collapse].
//!
//! [I]: the land's material (the Dummy's: `ground` is not in
//! materials.set); which pairs of pieces the scene tests and in which
//! order beyond the above (here every pair whose reach overlaps; the
//! standing pieces' slots against the moving ones'; units met, such as
//! the ogre, are left out; in av2i 892 of 9,460 contacts were body-body,
//! friction 0 and restitution 0.002 [R]) and the def's
//! material for every volume; the
//! order of the steps within the quant; a polyhedron volume's points
//! (drawn when the game loads the model, not modelled) come from a
//! private generator.

use m2_game::buildings::pieces::{self, MassVolume, Physics, Shape};
use m2_sim::rigid::Body;
use serde::{Deserialize, Serialize};

/// A broken piece stands this long from the break (0x53fdb0: +0x90 =
/// FUN_00420760(8.0)) [O] ...
pub const WAIT_MS: i64 = 8000;
/// ... then fades by delta/6 a quant and is deleted at 0 (0x540f60) [O].
pub const FADE_MS: i64 = 6000;

/// What every piece of one def shares (saved: its points were drawn from
/// the synced generator).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceMass {
    pub mass: f32,
    pub com: [f32; 3],
    pub inertia: [f32; 3],
    /// The volumes' boundary points in the piece's space (scale applied).
    pub points: Vec<[f32; 3]>,
    pub friction: f32,
    pub restitution: f32,
    /// The volumes as traceable.dll shapes with their frames in the
    /// piece's space (scale applied), for the contacts between pieces.
    #[serde(default)]
    pub shapes: Vec<(m2_sim::solid::Convex, [f32; 12])>,
    /// Each volume's random points (recentred, in its own frame) as the
    /// generator drew them, so that a piece's mass can be worked out per
    /// instance as UpdateBody does ([`piece_mass_at`]) without drawing.
    #[serde(default)]
    pub random: Vec<Vec<[f32; 3]>>,
}

/// A model volume's shape for traceable.dll.
pub(super) fn convex(s: &Shape) -> m2_sim::solid::Convex {
    use m2_sim::solid::Convex;
    match s {
        Shape::Box(h) => Convex::Box(*h),
        Shape::Cylinder { r, hh } => Convex::Cylinder { r: *r, hh: *hh },
        Shape::Sphere(r) => Convex::Sphere(*r),
        Shape::Polyhedron(p) => Convex::Poly(p.verts.clone()),
    }
}

fn flat(x: &m2_world::Matrix34) -> [f32; 12] {
    [x.rows[0][0], x.rows[0][1], x.rows[0][2], x.rows[1][0], x.rows[1][1], x.rows[1][2], x.rows[2][0], x.rows[2][1], x.rows[2][2], x.pos[0], x.pos[1], x.pos[2]]
}

/// One broken piece (saved).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceBody {
    /// The building and the piece's index in its site (for the renderer).
    pub owner: u64,
    pub index: u32,
    pub def: String,
    /// The body; None for a save before STATE_VERSION 51 (then
    /// `rest_at`).
    pub body: Option<Body>,
    /// When it broke (its fade starts [`WAIT_MS`] later).
    pub broke: i64,
    /// The body's world matrix when it broke (rows, then position).
    pub start: [f32; 12],
    /// 0x540100's flip counts and their 0.05 s deadlines, per component.
    pub flips: [i8; 6],
    pub until: [i64; 6],
    /// The rest test passed (+0x8c), and when.
    pub rested: Option<i64>,
    /// A save before 51: the straight fall's landing time.
    pub rest_at: Option<i64>,
    /// Where the dust rises (the body's position).
    pub at: [f32; 3],
    /// Kept for the save layout; it gates nothing. The pieces pair from
    /// their first simulated quant: the batch's first step has its pairs
    /// and hits, and in av2k/av2p makes no contacts only because
    /// IgnoreContact refuses every hit (8 of 8 in av2p), while in av2q 10
    /// of its 18 hits make contacts [R av2p-23600, av2q-39672].
    pub swept: bool,
}

impl PieceBody {
    /// A piece from a save before STATE_VERSION 51: it rests at `t` where
    /// the straight fall put it.
    pub fn legacy(t: i64, at: [f32; 3]) -> PieceBody {
        PieceBody { owner: 0, index: u32::MAX, def: String::new(), body: None, broke: t, start: [0.0; 12], flips: [0; 6], until: [0; 6], rested: None, rest_at: Some(t), at, swept: false }
    }

    /// How the piece moved since it broke: rotation (row-major, column
    /// vectors), from where, to where; None when it does not simulate.
    pub fn motion(&self) -> Option<([[f32; 3]; 3], [f32; 3], [f32; 3])> {
        let b = self.body.as_ref()?;
        let w = b.world();
        let r0 = row_major(&self.start);
        let r1 = row_major(&w);
        // Row-vector frames: v1 = v0 · R0ᵀ · R1 → as columns R1ᵀ · R0.
        let r = std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| r1[k][i] * r0[k][j]).sum::<f32>()));
        Some((r, [self.start[9], self.start[10], self.start[11]], [w[9], w[10], w[11]]))
    }
}

fn row_major(m: &[f32; 12]) -> [[f32; 3]; 3] {
    let n = |r: usize| {
        let v = [m[3 * r], m[3 * r + 1], m[3 * r + 2]];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
        v.map(|x| x / l)
    };
    [n(0), n(1), n(2)]
}

/// A piece def's body inputs: the model's volumes through their bones and
/// `scale`, their random points from `next` (in volume order, a
/// polyhedron's from `poly`), the def's mass and default material.
pub fn piece_mass(vfs: &m2_vfs::Vfs, def_path: &str, scale: f32, mut next: impl FnMut() -> u32, mut poly: impl FnMut() -> u32) -> Option<PieceMass> {
    let dir = def_path.rsplit_once('/').map_or("", |p| p.0);
    let stem = def_path.rsplit('/').next()?.trim_end_matches(".def");
    let doc = m2_sdl::parse(&vfs.read(&format!("{dir}/{stem}.mdl")).ok()?).ok()?;
    let def = pieces::PieceDef::parse(&vfs.read(def_path).ok()?).ok()?;
    let mats = pieces::Materials::load(vfs).unwrap_or_default();
    let sk = m2_world::Skeleton::parse(&doc);
    let world = sk.world();
    let k = m2_world::Matrix34 { rows: [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]], pos: [0.0; 3] };
    let (mut vols, mut points, mut shapes, mut random) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut material = def.default_material.clone();
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let Some(mut shape) = Shape::of(v) else { continue };
        let bone = v.children().find(|c| c.name.eq_ignore_ascii_case("bone")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str).unwrap_or("");
        let bw = sk.find(bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
        let frame = super::defs::volume_frame(v).then(&bw).then(&k);
        shapes.push((convex(&shape), flat(&frame)));
        let mut pts = match shape {
            Shape::Polyhedron(_) => shape.random_points(100_000, &mut poly),
            _ => shape.random_points(100_000, &mut next),
        };
        shape.recentre(&mut pts);
        let bpts: Vec<[f32; 3]> = match &shape {
            Shape::Polyhedron(p) => p.verts.clone(),
            _ => super::defs::boundary_points_of(v),
        };
        points.extend(bpts.into_iter().map(|p| frame.transform(p)));
        if let Some(m) = v.children().find(|c| c.name.eq_ignore_ascii_case("material")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str) {
            material.get_or_insert_with(|| m.to_owned());
        }
        let density = v.children().find(|c| c.name.eq_ignore_ascii_case("density")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_f64).unwrap_or(1.0) as f32;
        random.push(pts.clone());
        vols.push(MassVolume { rows: frame.rows, pos: frame.pos, weight: density as f64 * shape.cubature() as f64, points: pts });
    }
    let mass = def.mass.unwrap_or(1.0);
    let m = pieces::mass_props(&vols, mass)?;
    let Physics { friction, restitution } = material.as_deref().map_or(pieces::DUMMY, |t| mats.physics(t));
    Some(PieceMass { mass, com: m.com, inertia: m.inertia, points, friction, restitution, shapes, random })
}

/// The piece's area box at world matrix `w`: min x, y, z, then max. The
/// area's shape is the box of the boundary points in the piece's own space,
/// and the storage takes the world box of its eight corners [R av2m-32208:
/// `au` and the partners' `cl` boxes; a turned piece's box is wider than
/// its points' world box] (eZones::UpdateArea 0x10096af0 transforms the
/// zone's shape by the entity matrix [O]).
pub fn boundary_box(m: &PieceMass, w: &[f32; 12]) -> [f32; 6] {
    let mut l = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
    for q in &m.points {
        for i in 0..3 {
            l[i] = l[i].min(q[i]);
            l[3 + i] = l[3 + i].max(q[i]);
        }
    }
    let mut b = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
    for c in 0..8 {
        let q = [l[if c & 1 != 0 { 3 } else { 0 }], l[if c & 2 != 0 { 4 } else { 1 }], l[if c & 4 != 0 { 5 } else { 2 }]];
        let p = [q[0] * w[0] + q[1] * w[3] + q[2] * w[6] + w[9], q[0] * w[1] + q[1] * w[4] + q[2] * w[7] + w[10], q[0] * w[2] + q[1] * w[5] + q[2] * w[8] + w[11]];
        for i in 0..3 {
            b[i] = b[i].min(p[i]);
            b[3 + i] = b[3 + i].max(p[i]);
        }
    }
    b
}

/// Two boxes overlap on every axis (eStorage::Collide 0x1010d400: the
/// sweep's x and y intervals, then z strictly) [O].
pub fn boxes_meet(a: &[f32; 6], b: &[f32; 6]) -> bool {
    (0..3).all(|i| a[i] < b[3 + i] && b[i] < a[3 + i])
}

/// [`piece_mass`] for one instance, as UpdateBody works it out at entity
/// matrix `m` (entity +0x30) from `base`'s random points:
/// - each volume's world is its frame times its bone (0x10091a60) and the
///   bones' locals (0x10018130) down to the entity, all 0x10019690 [O];
/// - the entity's `scale` (+0x60) applies once more below `m`, which may
///   carry it too: OnPlacementChange 0x10003940 copies +0x30, scales its
///   rows by +0x60 (Matrix33::Scale) and makes that the root bone's local
///   (eBone::MatrixBase 0x100182e0), the root having no parent [O]
///   [R av2j: house1's 0.9 pieces sum their volumes at 0.81 under a
///   scaled matrix and at 0.9 under a piece re-broken while unscaled];
/// - the centre, the inverse of `m` and the inertia are
///   [`pieces::mass_props_at`].
pub fn piece_mass_at(vfs: &m2_vfs::Vfs, def_path: &str, base: &PieceMass, scale: f32, m: [f32; 12]) -> Option<pieces::MassProps> {
    let (vols, world) = instance_volumes(vfs, def_path, base, scale, m)?;
    pieces::mass_props_at(&vols, &world, &m, base.mass)
}

/// [`piece_mass_at`]'s volumes (weights, random points) and their world
/// matrices (eVolume +0x20).
fn instance_volumes(vfs: &m2_vfs::Vfs, def_path: &str, base: &PieceMass, scale: f32, m: [f32; 12]) -> Option<(Vec<MassVolume>, Vec<pieces::M34>)> {
    use pieces::{m34_mul, M34};
    let dir = def_path.rsplit_once('/').map_or("", |p| p.0);
    let stem = def_path.rsplit('/').next()?.trim_end_matches(".def");
    let doc = m2_sdl::parse(&vfs.read(&format!("{dir}/{stem}.mdl")).ok()?).ok()?;
    let sk = m2_world::Skeleton::parse(&doc);
    let m34 = |x: &m2_world::Matrix34| -> M34 { [x.rows[0][0], x.rows[0][1], x.rows[0][2], x.rows[1][0], x.rows[1][1], x.rows[1][2], x.rows[2][0], x.rows[2][1], x.rows[2][2], x.pos[0], x.pos[1], x.pos[2]] };
    let top = m34_mul(&[scale, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0], &m);
    // Bone worlds: each local then its parent's world, the top bone's parent the entity.
    let mut bw: Vec<M34> = Vec::with_capacity(sk.bones.len());
    for b in &sk.bones {
        let parent = b.parent.and_then(|i| bw.get(i).copied()).unwrap_or(top);
        bw.push(m34_mul(&m34(&b.local), &parent));
    }
    let (mut vols, mut world) = (Vec::new(), Vec::new());
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let Some(shape) = Shape::of(v) else { continue };
        let bone = v.children().find(|c| c.name.eq_ignore_ascii_case("bone")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str).unwrap_or("");
        let parent = sk.find(bone).and_then(|i| bw.get(i).copied()).unwrap_or(top);
        let density = v.children().find(|c| c.name.eq_ignore_ascii_case("density")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_f64).unwrap_or(1.0) as f32;
        let points = base.random.get(vols.len())?.clone();
        vols.push(MassVolume { rows: [[0.0; 3]; 3], pos: [0.0; 3], weight: density as f64 * shape.cubature() as f64, points });
        world.push(m34_mul(&m34(&super::defs::volume_frame(v)), &parent));
    }
    Some((vols, world))
}

/// A new body for a piece of `mass` at world matrix `m` (rows with the
/// scale, then position), struck by `impulse` towards `point` (0x53fdb0)
/// in a quant of `delta` seconds.
pub fn break_body(mass: &PieceMass, m: [f32; 12], impulse: [f32; 3], point: Option<[f32; 3]>, delta: f32) -> Body {
    let mut b = Body { gravity: [0.0, 0.0, -9.81], lin_damp: 0.0, ang_damp: 2.0, mass: mass.mass, inertia: mass.inertia, com: mass.com, dirty: true, ..Default::default() };
    b.set_world(&m);
    b.derive();
    let here = [m[9], m[10], m[11]];
    let mut d = point.map_or([0.0; 3], |p| [p[0] - here[0], p[1] - here[1], p[2] - here[2]]);
    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if l2 > 0.0 {
        let k = 1.0 / l2.sqrt();
        d = d.map(|x| x * k);
    }
    let at = [here[0] + d[0], here[1] + d[1], here[2] + d[2]];
    if impulse == [0.0; 3] {
        return b;
    }
    // xEntity::ImpulsiveForce 0x1005d580: the largest component of
    // (at - centre) × J over the largest inertia, plus the largest spin.
    let r = [at[0] - b.pos[0], at[1] - b.pos[1], at[2] - b.pos[2]];
    let j = impulse;
    let c = [j[2] * r[1] - j[1] * r[2], r[2] * j[0] - j[2] * r[0], j[1] * r[0] - r[1] * j[0]];
    let big = |v: [f32; 3]| v[0].max(v[1]).max(v[2]);
    let w = big(c) / big(b.inertia) + big(b.ang);
    let cap = (0.25 / delta) * 6.283_185_5;
    if cap < w {
        let s = cap / w;
        b.impulse_at(j.map(|x| x * s), at);
        b.impulse(j.map(|x| x * (1.0 - s)));
    } else {
        b.impulse_at(j, at);
    }
    b
}

/// 0x540100 for component `i` of `v` at `now` (ms): true once its sign
/// flipped more than 3 times, each within 0.05 s.
pub fn flip_test(p: &mut PieceBody, i: usize, v: f32, now: i64) -> bool {
    if !(v.abs() > 0.05) {
        return false;
    }
    let c = p.flips[i];
    let even = c % 2 == 0;
    let due = p.until[i] != 0 && p.until[i] <= now;
    if (even && v > 0.0) || (!even && v < 0.0) {
        p.flips[i] = c.saturating_add(1);
        p.until[i] = now + 50;
    } else if due {
        p.until[i] = 0;
        p.flips[i] = if even { 0 } else { 1 };
        return false;
    }
    p.flips[i] > 3
}

/// The contacts between two pieces' bodies (`a`, `b` index `bodies`):
/// for each pair of their volumes that intersect (0x10053ed0 →
/// `eVolume::Collide` 0x10091b20 → traceable.dll `xTraceable::Intersecting`
/// 0x1000bd70, [`m2_sim::solid`]), 0x10053990's generic contact
/// (0x100530f0): point and normal of the penetration, its depth at most
/// 0.5, friction 0, restitution the smaller of the two (0x100568d0) [O].
/// Returns (point, normal, depth, restitution).
fn piece_contacts(wa: [f32; 12], wb: [f32; 12], ma: &PieceMass, mb: &PieceMass, dirs: &[[f32; 3]]) -> Vec<([f32; 3], [f32; 3], f32, f32)> {
    use m2_sim::solid::{intersecting, Placed};
    let reach = |m: &PieceMass, w: &[f32; 12]| {
        let s = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt().max(1.0);
        m.points.iter().map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()).fold(0.0f32, f32::max) * s
    };
    let d = [wb[9] - wa[9], wb[10] - wa[10], wb[11] - wa[11]];
    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    let r = reach(ma, &wa) + reach(mb, &wb);
    if l2 > r * r {
        return Vec::new();
    }
    let (_, e) = m2_sim::contact::combine(m2_sim::contact::Material { friction: ma.friction, restitution: ma.restitution }, m2_sim::contact::Material { friction: mb.friction, restitution: mb.restitution });
    let mut out = Vec::new();
    for (sa, fa) in &ma.shapes {
        let pa = Placed { shape: sa, m: pieces::m34_mul(fa, &wa) };
        for (sb, fb) in &mb.shapes {
            let pb = Placed { shape: sb, m: pieces::m34_mul(fb, &wb) };
            // 0x10053c50 keeps a hit whose normal faces along the
            // entities' direction (+0x5c) only when the pair's +0x58 flag
            // (both zones' +0xc0 byte 4, 0x10053ed0) is set [O]; it is 0
            // for every piece hit, so each penetration is a contact
            // [R av2p-23600, av2q-39672: 4268 of 4268 hits g 0; 455 of
            // their 3073 contacts face along it].
            let Some(p) = intersecting(&pa, &pb, dirs) else { continue };
            out.push((p.point, p.normal, p.depth.min(0.5), e));
        }
    }
    out
}

/// A unit's contact volumes as the pieces meet them.
#[derive(Clone)]
pub(super) struct UnitPartner {
    pub id: super::Id,
    /// Each contact volume's shape and world matrix (eVolume +0x20).
    pub vols: Vec<(m2_sim::solid::Convex, [f32; 12])>,
    /// Its area's box in the storage (the zones' box through its matrix).
    pub bx: [f32; 6],
    pub material: pieces::Physics,
}

/// The contacts between a piece's volumes (frames on `wa`) and a unit's:
/// every penetration, as [`piece_contacts`] (0x100530f0: depth at most
/// 0.5, friction 0, the smaller restitution) [O].
fn unit_contacts(wa: [f32; 12], ma: &PieceMass, u: &UnitPartner, dirs: &[[f32; 3]]) -> Vec<([f32; 3], [f32; 3], f32, f32)> {
    use m2_sim::solid::{intersecting, Placed};
    let (_, e) = m2_sim::contact::combine(m2_sim::contact::Material { friction: ma.friction, restitution: ma.restitution }, m2_sim::contact::Material { friction: u.material.friction, restitution: u.material.restitution });
    let mut out = Vec::new();
    for (sa, fa) in &ma.shapes {
        let pa = Placed { shape: sa, m: pieces::m34_mul(fa, &wa) };
        for (sb, wb) in &u.vols {
            let Some(p) = intersecting(&pa, &Placed { shape: sb, m: *wb }, dirs) else { continue };
            out.push((p.point, p.normal, p.depth.min(0.5), e));
        }
    }
    out
}

/// Whether any volume of one piece meets one of the other's (eVolume::
/// Collide's result, no facing test) [O].
fn volumes_meet(wa: [f32; 12], wb: [f32; 12], ma: &PieceMass, mb: &PieceMass, dirs: &[[f32; 3]]) -> bool {
    use m2_sim::solid::{intersecting, Placed};
    ma.shapes.iter().any(|(sa, fa)| {
        let pa = Placed { shape: sa, m: pieces::m34_mul(fa, &wa) };
        mb.shapes.iter().any(|(sb, fb)| intersecting(&pa, &Placed { shape: sb, m: pieces::m34_mul(fb, &wb) }, dirs).is_some())
    })
}

impl super::World {
    /// A piece's volumes and its standing matrix: at its bone as the
    /// break places it, its volumes from the model (the points, unused
    /// here, from a private generator). None when the building or the
    /// piece is unknown.
    fn standing_piece(&mut self, owner: u64, index: u32) -> Option<(PieceMass, [f32; 12], String)> {
        let id = owner as super::Id;
        let e = self.ents.get(&id)?;
        let (name, pos, z, fwd, scale) = (e.def.name.clone(), e.pos, e.z, e.fwd, e.def.scale);
        let site = self.piece_site(&name)?;
        let p = site.pieces.get(index as usize)?;
        let l = (fwd.x * fwd.x + fwd.y * fwd.y).sqrt();
        let f = if l > 0.0 { [fwd.x / l, fwd.y / l] } else { [1.0, 0.0] };
        let key = (p.def.clone(), scale.to_bits());
        if !self.piece_static.contains_key(&key) {
            let path = self.defs.def_path(&p.def);
            let mut own = m2_sim::num::Lcg::new(0x5eed_0f52);
            let mut poly = m2_sim::num::Lcg::new(0x9017_0f52);
            let m = path.and_then(|path| piece_mass(&self.vfs, &path, scale, || own.next_raw(), || poly.next_raw()));
            self.piece_static.insert(key.clone(), m);
        }
        let m = self.piece_static[&key].clone()?;
        let (x, y, zz) = (p.bone[0] * scale, p.bone[1] * scale, p.bone[2] * scale);
        let at = [pos.x + f[0] * x - f[1] * y, pos.y + f[1] * x + f[0] * y, z + zz];
        // The piece entity's matrix carries no scale while it stands (the
        // entity scale applies once, in the volumes' frames); only the
        // break sets the scaled one (0x53fdb0) [R av2k-56988: the standing
        // volumes the batch met lie where the scale applies once, the
        // broken pieces' at the break where it applies twice].
        Some((m, [f[0], f[1], 0.0, -f[1], f[0], 0.0, 0.0, 0.0, 1.0, at[0], at[1], at[2]], p.def.to_ascii_lowercase()))
    }

    /// The standing pieces of the buildings the moving pieces broke from,
    /// as contact partners without bodies [R av2k-56988: pieces collide
    /// with their house's unbroken ones, `ct` with no second body]: each
    /// built, unbroken piece at its standing matrix, with its site index.
    pub(super) fn static_pieces(&mut self, idx: &[usize]) -> Vec<(PieceMass, [f32; 12], String, (u64, u32))> {
        let mut owners: Vec<u64> = idx.iter().map(|&i| self.piece_bodies[i].owner).collect();
        owners.sort_unstable();
        owners.dedup();
        let mut out = Vec::new();
        for o in owners {
            let Some(memo) = self.piece_memo.get(&(o as super::Id)).cloned() else { continue };
            for i in 0..memo.built.len() {
                if !memo.built[i] || memo.broken.get(i).copied().unwrap_or(true) {
                    continue;
                }
                if let Some((m, w, n)) = self.standing_piece(o, i as u32) {
                    out.push((m, w, n, (o, i as u32)));
                }
            }
        }
        out
    }

    /// The units the falling pieces can meet: each posed unit's contact
    /// volumes where its zones last put them (`PoseState::zoned`, else its
    /// pose), through its matrix, and its area's box.
    pub(super) fn unit_partners(&self) -> Vec<UnitPartner> {
        #[cfg(test)]
        if let Some(u) = &self.unit_partners_rec {
            return u.clone();
        }
        let mut out = Vec::new();
        for (&id, st) in &self.poses {
            let Some(e) = self.ents.get(&id) else { continue };
            let Some(m) = e.def.pose.as_deref() else { continue };
            let Some(pose) = st.zoned.as_ref().or(st.pose.as_ref()) else { continue };
            let Some(local) = st.local else { continue };
            let f = e.fwd;
            let em = m2_world::Matrix34 { rows: [[f.x, f.y, 0.0], [-f.y, f.x, 0.0], [0.0, 0.0, 1.0]], pos: [e.pos.x, e.pos.y, e.z] };
            let vols: Vec<(m2_sim::solid::Convex, [f32; 12])> = m.volume_frames(pose).into_iter().filter(|(_, _, contact)| *contact).map(|(sh, fr, _)| (sh, flat(&fr.then(&em)))).collect();
            if vols.is_empty() {
                continue;
            }
            let mut bx = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
            for c in 0..8 {
                let q = [local[if c & 1 == 0 { 0 } else { 3 }], local[if c & 2 == 0 { 1 } else { 4 }], local[if c & 4 == 0 { 2 } else { 5 }]];
                let w = em.transform(q);
                for j in 0..3 {
                    bx[j] = bx[j].min(w[j]);
                    bx[j + 3] = bx[j + 3].max(w[j]);
                }
            }
            out.push(UnitPartner { id, vols, bx, material: m.material });
        }
        out
    }

    /// Whether two pieces of one building pass through each other while
    /// they stand: their standing areas' boxes meet and a volume pair's
    /// Collide finds the overlap [O eStorage, eVolume::Collide]. Cached
    /// (model data, not saved).
    pub(super) fn pieces_overlap(&mut self, owner: u64, a: u32, b: u32) -> bool {
        if a == b || a == u32::MAX || b == u32::MAX {
            return false;
        }
        let key = (owner, a.min(b), a.max(b));
        if let Some(&v) = self.piece_overlap.get(&key) {
            return v;
        }
        let v = match (self.standing_piece(owner, key.1), self.standing_piece(owner, key.2)) {
            (Some((ma, wa, _)), Some((mb, wb, _))) => boxes_meet(&boundary_box(&ma, &wa), &boundary_box(&mb, &wb)) && volumes_meet(wa, wb, &ma, &mb, &m2_sim::solid::directions()),
            _ => false,
        };
        self.piece_overlap.insert(key, v);
        v
    }

    /// The pieces that pass through each other while unbroken stop
    /// contacting each other. Game::M2CollisionProcessor::IgnoreContact
    /// (0x53e5a0) refuses a pair when either piece's BuildingPiece list
    /// (+0x1c, u16 entity ids; 0x53e700) holds the other; the list grows
    /// on NC_Overlap (BuildingPiece notify 0x1e, 0x5416d0): a piece not
    /// broken (+0x3a) overlapping a BuildingPiece not broken adds its id;
    /// it is neither saved (0x540b30) nor read (0x540880), so a game
    /// load rebuilds it from the overlaps of the pieces then unbroken [O
    /// REA]; the port saves it (STATE_VERSION 51) so a restore replays
    /// exactly, and rebuilds it so only for a save without it.
    /// `standing[i]`: piece i is built and unbroken now; called before
    /// each fall breaks pieces and after each rise, the moments the set of
    /// unbroken pieces changes (standing pieces do not move, so their
    /// overlaps are those of their standing matrices) [R av2p-23600: 72 of
    /// the 77 refused piece pairs met with a volume hit before either
    /// broke, none of the 1135 accepted ones did].
    pub(super) fn note_piece_overlaps(&mut self, owner: super::Id, standing: &[bool]) {
        let up: Vec<u32> = (0..standing.len()).filter(|&i| standing[i]).map(|i| i as u32).collect();
        for (k, &a) in up.iter().enumerate() {
            for &b in &up[k + 1..] {
                if self.pieces_overlap(owner as u64, a, b) {
                    self.piece_ignore.insert((owner as u64, a, b));
                }
            }
        }
    }

    /// Whether the contact between two pieces of one building is refused
    /// (see [`Self::note_piece_overlaps`]).
    fn piece_ignored(&self, owner: u64, a: u32, b: u32) -> bool {
        self.piece_ignore.contains(&(owner, a.min(b), a.max(b)))
    }

    /// The pieces' quant: ground contacts, the contact quant, every body's
    /// step, then each piece extender's rest test and draw. Old saves'
    /// pieces rest when their straight fall lands.
    pub(super) fn piece_bodies_quant(&mut self) {
        let now = self.now();
        let dt = self.clock.delta as f32;
        if dt > 0.0 {
            let idx: Vec<usize> = (0..self.piece_bodies.len()).filter(|&i| self.piece_bodies[i].body.is_some()).collect();
            let mut bodies: Vec<Body> = idx.iter().map(|&i| self.piece_bodies[i].body.unwrap()).collect();
            let statics = self.static_pieces(&idx);
            let units = self.unit_partners();
            let dirs = m2_sim::solid::directions();
            let mut list = Vec::new();
            let dbg = std::env::var_os("M2_DBG_CONTACTS").is_some();
            let mut seen: Vec<String> = Vec::new();
            // The areas' boxes: each body's follows its step (the quant
            // before), the standing pieces' their placement; the storage
            // pairs the areas whose boxes meet and Collide walks only those
            // [O eStorage::Collide 0x1010d400; R av2m-32208: the walked
            // standing partners are exactly the boxes that meet].
            let boxes: Vec<Option<[f32; 6]>> = idx.iter().enumerate().map(|(k, &i)| self.piece_mass.get(&self.piece_bodies[i].def).map(|m| boundary_box(m, &bodies[k].world()))).collect();
            let sboxes: Vec<[f32; 6]> = statics.iter().map(|(m, sw, _, _)| boundary_box(m, sw)).collect();
            // The volumes' world frames the contacts use: a piece's first
            // simulated quant still has the frames of where it stood (the
            // volumes' world transforms follow the entity's matrix only
            // after its first step), later ones its body's [R av2p-23600:
            // at the batch's first Collide the volumes lie where the piece
            // stood (the entity scale once), object11's small box 0.08 off
            // the break's matrix; the port's hits there with
            // nati_object37 and object20 are misses in the game].
            let cw: Vec<[f32; 12]> = idx.iter().enumerate().map(|(k, &i)| {
                let (o, n, swept) = (self.piece_bodies[i].owner, self.piece_bodies[i].index, self.piece_bodies[i].swept);
                if swept { None } else { self.standing_piece(o, n).map(|(_, w, _)| w) }.unwrap_or_else(|| bodies[k].world())
            }).collect();
            // Each entity's quant in turn [O]: its zones' QuantBefore
            // (0x10097680) collides it with what its points found, the pair
            // going to the area with the lower storage slot (the piece
            // earlier in the part order, then the standing pieces [I:
            // their slots]), then
            // its simulator's SimulateBody adds the ground contacts
            // [R av2k-56988: each body's `pr` rows, then its `sb`].
            for (k, &i) in idx.iter().enumerate() {
                if !self.piece_mass.contains_key(&self.piece_bodies[i].def) {
                    continue;
                }
                // The pair goes to the piece with the lower storage slot,
                // which follows the building's part order, not the order
                // the pieces broke [R av2k/av2p/av2q: 28-15, 28-35, 35-12,
                // 35-15, 39-13, 38-11, 12-15 are collided in the first
                // one's quant, each in all three].
                for (kb, &ib) in idx.iter().enumerate() {
                    if kb == k || (self.piece_bodies[ib].owner, self.piece_bodies[ib].index) < (self.piece_bodies[i].owner, self.piece_bodies[i].index) {
                        continue;
                    }
                    if !matches!((boxes[k], boxes[kb]), (Some(a), Some(b)) if boxes_meet(&a, &b)) {
                        continue;
                    }
                    let (oa, ia, ob, ibx) = (self.piece_bodies[i].owner, self.piece_bodies[i].index, self.piece_bodies[ib].owner, self.piece_bodies[ib].index);
                    if oa == ob && self.piece_ignored(oa, ia, ibx) {
                        continue;
                    }
                    let Some(mb) = self.piece_mass.get(&self.piece_bodies[ib].def) else { continue };
                    let Some(m) = self.piece_mass.get(&self.piece_bodies[i].def) else { continue };
                    for (p, n, d, e) in piece_contacts(cw[k], cw[kb], m, mb, &dirs) {
                        if dbg {
                            seen.push(format!("body {k}-{kb} p {p:?} n {n:?} d {d}"));
                        }
                        list.push(m2_sim::contact::Contact::new(&mut bodies, [Some(k), Some(kb)], p, n, d, 0.0, e));
                    }
                }
                for ((sm, sw, sname, (so, si)), sbx) in statics.iter().zip(&sboxes) {
                    if !boxes[k].is_some_and(|b| boxes_meet(&b, sbx)) {
                        continue;
                    }
                    let (oa, ia) = (self.piece_bodies[i].owner, self.piece_bodies[i].index);
                    if oa == *so && self.piece_ignored(oa, ia, *si) {
                        continue;
                    }
                    let Some(m) = self.piece_mass.get(&self.piece_bodies[i].def) else { continue };
                    for (p, n, d, e) in piece_contacts(cw[k], *sw, m, sm, &dirs) {
                        if dbg {
                            let cs = |m: &PieceMass, w: &[f32; 12]| m.shapes.iter().map(|(sh, fr)| { let c = pieces::m34_mul(fr, w); format!("{:?}@{:?}", sh, &c[9..]) }).collect::<Vec<_>>();
                            seen.push(format!("static {k} {sname} p {p:?} n {n:?} d {d}\n    body vols {:?}\n    static vols {:?}", cs(m, &cw[k]), cs(sm, sw)));
                        }
                        list.push(m2_sim::contact::Contact::new(&mut bodies, [Some(k), None], p, n, d, 0.0, e));
                    }
                }
                // Then the units whose areas meet the piece's, after the
                // standing pieces [R av2q-39672: boss_ogre's `pr` row last
                // in each piece's]: a unit does not simulate, so its side
                // is static, and IgnoreContact is scene.dll's rule alone (no
                // BuildingPiece list) [O], which refused none of the ogre's
                // hits [R av2q].
                for u in &units {
                    if !boxes[k].is_some_and(|b| boxes_meet(&b, &u.bx)) {
                        continue;
                    }
                    let Some(m) = self.piece_mass.get(&self.piece_bodies[i].def) else { continue };
                    for (p, n, d, e) in unit_contacts(cw[k], m, u, &dirs) {
                        if dbg {
                            seen.push(format!("unit {k} {} p {p:?} n {n:?} d {d}", u.id));
                        }
                        list.push(m2_sim::contact::Contact::new(&mut bodies, [Some(k), None], p, n, d, 0.0, e));
                    }
                }
                let Some(m) = self.piece_mass.get(&self.piece_bodies[i].def) else { continue };
                let w = bodies[k].world();
                let pts: Vec<[f32; 3]> = m.points.iter().map(|q| [q[0] * w[0] + q[1] * w[3] + q[2] * w[6] + w[9], q[0] * w[1] + q[1] * w[4] + q[2] * w[7] + w[10], q[0] * w[2] + q[1] * w[5] + q[2] * w[8] + w[11]]).collect();
                let gc = m2_sim::rigid::ground_contacts(&pts, |x, y| self.ground(m2_sim::loco::V2::new(x, y)), |x, y| {
                    let (nx, ny) = self.normal(m2_sim::loco::V2::new(x, y));
                    [nx, ny, (1.0 - nx * nx - ny * ny).max(0.0).sqrt()]
                });
                let vol = m2_sim::contact::Material { friction: m.friction, restitution: m.restitution };
                let land = m2_sim::contact::Material { friction: pieces::DUMMY.friction, restitution: pieces::DUMMY.restitution };
                for g in &gc {
                    if dbg {
                        seen.push(format!("ground {k} p {:?} n {:?} d {}", g.point, g.normal, g.depth));
                    }
                    list.push(m2_sim::contact::ground(&mut bodies, k, g, land, vol));
                }
            }
            if dbg && !seen.is_empty() {
                eprintln!("contacts at {now} ms ({} standing pieces):\n  {}", statics.len(), seen.join("\n  "));
            }
            m2_sim::contact::quant(list, &mut bodies, dt);
            for (k, &i) in idx.iter().enumerate() {
                bodies[k].integrate(dt);
                let p = &mut self.piece_bodies[i];
                p.body = Some(bodies[k]);
                p.at = bodies[k].pos;
                p.swept = true;
            }
        }
        let mut gone = Vec::new();
        for i in 0..self.piece_bodies.len() {
            let p = &mut self.piece_bodies[i];
            if let Some(t) = p.rest_at {
                if t <= now {
                    let at = p.at;
                    if (self.rng.next_raw() >> 8) & 1 != 0 {
                        self.events.push(super::Event::PieceDust(at));
                    }
                    gone.push(i);
                }
                continue;
            }
            if now - p.broke >= WAIT_MS + FADE_MS {
                gone.push(i);
                continue;
            }
            if p.rested.is_some() {
                continue;
            }
            let Some(b) = p.body else { continue };
            let v = [b.vel[0], b.vel[1], b.vel[2], b.ang[0], b.ang[1], b.ang[2]];
            if (0..6).any(|c| flip_test(p, c, v[c], now)) {
                p.rested = Some(now);
                if std::env::var_os("M2_DBG_REST").is_some() {
                    eprintln!("piece rest at {now} ms (broke {}) v {v:?}", p.broke);
                }
                let at = p.at;
                if (self.rng.next_raw() >> 8) & 1 != 0 {
                    // 0x5400a0: the simulation ends and the opacity drops
                    // to 0 with the wait cleared, so the next quant's fade
                    // deletes the piece (or hides it while its building
                    // stands); the dust rises in its place.
                    self.events.push(super::Event::PieceDust(at));
                    gone.push(i);
                }
            }
        }
        for i in gone.into_iter().rev() {
            self.piece_bodies.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replay of run av2i-45456 (13_giant_ogre, record_rigid.js): every
    /// piece def's first break draws its points from the generator state
    /// the break left (`brk` rng), and `piece_mass` from the shipped model
    /// gives the mass, centre and inertia UpdateBody logged (`ub`), the
    /// mass exactly, the inertia and centre to 1e-4 relative [R].
    #[test]
    fn av2i_piece_bodies_match_the_game() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let Ok(text) = std::fs::read_to_string("D:/m2native/target/oracle-recordings/av2i-45456/m2oracle-45456-rigid.jsonl") else { return };
        let rows: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let f = |v: &serde_json::Value| f32::from_bits(v.as_u64().unwrap() as u32);
        let v3 = |v: &serde_json::Value| [f(&v[0]), f(&v[1]), f(&v[2])];
        let index = m2_render::scene::DefIndex::new(&vfs);
        let mut seen = std::collections::BTreeSet::new();
        let (mut checked, mut exact, mut skipped) = (0, 0, Vec::new());
        let (mut worst, mut worst_at) = (0f32, 0f32);
        for (i, r) in rows.iter().enumerate() {
            if r["ev"] != "brk" || r["j"].is_null() {
                continue;
            }
            let name = r["name"].as_str().unwrap().to_owned();
            if !seen.insert(name.clone()) {
                continue;
            }
            // Its UpdateBody (before the next break), and its body's matrix.
            let rest = &rows[i + 1..];
            let end = rest.iter().position(|o| o["ev"] == "brk").unwrap_or(rest.len());
            let Some(ub) = rest[..end].iter().find(|o| o["ev"] == "ub") else {
                skipped.push(name);
                continue;
            };
            let Some(body) = rest.iter().find(|o| o["ev"] == "body" && o["body"] == ub["body"]) else {
                skipped.push(name);
                continue;
            };
            let m: Vec<f32> = body["m"].as_array().unwrap().iter().map(f).collect();
            let scale = (m[6] * m[6] + m[7] * m[7] + m[8] * m[8]).sqrt();
            let Some(path) = index.path(&name) else {
                skipped.push(name);
                continue;
            };
            let mut g = m2_sim::num::Lcg { state: r["rng"][0].as_u64().unwrap() as u32, counter: 0 };
            let mut poly = m2_sim::num::Lcg::new(1);
            let mm: [f32; 12] = std::array::from_fn(|k| m[k]);
            let Some(pm) = piece_mass(&vfs, path, scale, || g.next_raw(), || poly.next_raw()) else {
                skipped.push(name);
                continue;
            };
            if let Some(at) = piece_mass_at(&vfs, path, &pm, scale, mm) {
                let bits = |v: [f32; 3]| v.map(f32::to_bits);
                if bits(at.inertia) == bits(v3(&ub["inertia"])) && bits(at.com) == bits(v3(&ub["com"])) {
                    exact += 1;
                }
                let gi = v3(&ub["inertia"]);
                let gs = gi.iter().fold(0f32, |a, x| a.max(x.abs()));
                worst_at = (0..3).fold(worst_at, |w: f32, k| w.max((at.inertia[k] - gi[k]).abs() / gs));
            }
            let (mass, inertia, com) = (f(&ub["mass"]), v3(&ub["inertia"]), v3(&ub["com"]));
            assert_eq!(pm.mass, mass, "{name} mass");
            let close = |a: f32, b: f32, s: f32| (a - b).abs() <= 1e-4 * s.max(1.0);
            let s = inertia.iter().fold(0f32, |a, x| a.max(x.abs()));
            worst = (0..3).fold(worst, |w: f32, k| w.max((pm.inertia[k] - inertia[k]).abs() / s));
            assert!((0..3).all(|k| close(pm.inertia[k], inertia[k], s)), "{name} inertia {:?} game {inertia:?}", pm.inertia);
            assert!((0..3).all(|k| close(pm.com[k], com[k], 1.0)), "{name} centre {:?} game {com:?}", pm.com);
            checked += 1;
        }
        eprintln!("{checked} checked; inertia worst rel. error {worst:e} per def, {worst_at:e} per instance; {exact} bit-exact per instance; skipped {skipped:?}");
        assert!(checked >= 40, "{checked} checked, skipped {skipped:?}");
    }

    /// Run av2j-29540 (13_giant_ogre, record_rigid.js with `mp`): each
    /// break's UpdateBody (`ub`) from the entity matrix 0x100766f0 inverted
    /// (`mp` m) and the def's points (its first break's generator state),
    /// through [`piece_mass_at`].
    #[test]
    fn av2j_piece_mass_per_instance() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let Ok(text) = std::fs::read_to_string("D:/m2native/target/oracle-recordings/av2j-29540/m2oracle-29540-rigid.jsonl") else { return };
        let rows: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let f = |v: &serde_json::Value| f32::from_bits(v.as_u64().unwrap() as u32);
        let v3 = |v: &serde_json::Value| [f(&v[0]), f(&v[1]), f(&v[2])];
        let index = m2_render::scene::DefIndex::new(&vfs);
        let mut first: std::collections::HashMap<String, u32> = Default::default();
        // An entity's scale: its matrix's at its first UpdateBody.
        let mut scale: std::collections::HashMap<String, f32> = Default::default();
        let (mut n, mut exact, mut com_exact, mut worst) = (0, 0, 0, 0f32);
        let (mut cw_exact, mut cw_worst) = (0, 0f32);
        for (i, r) in rows.iter().enumerate() {
            if r["ev"] != "brk" || r["j"].is_null() {
                continue;
            }
            let name = r["name"].as_str().unwrap().to_owned();
            let state = *first.entry(name.clone()).or_insert(r["rng"][0].as_u64().unwrap() as u32);
            let rest = &rows[i + 1..];
            let end = rest.iter().position(|o| o["ev"] == "brk").unwrap_or(rest.len());
            let Some(k) = rest[..end].iter().position(|o| o["ev"] == "mp" && o["e"] == r["e"]) else { continue };
            // The UpdateBody exit that follows this entity's 0x100766f0.
            let (mp, Some(ub)) = (&rest[k], rest[k..].iter().find(|o| o["ev"] == "ub")) else { continue };
            let Some(path) = index.path(&name) else { continue };
            let m: [f32; 12] = std::array::from_fn(|k| f(&mp["m"][k]));
            let sc = *scale.entry(r["e"].as_str().unwrap().to_owned()).or_insert_with(|| (m[6] * m[6] + m[7] * m[7] + m[8] * m[8]).sqrt());
            let mut g = m2_sim::num::Lcg { state, counter: 0 };
            let mut poly = m2_sim::num::Lcg::new(1);
            let Some(base) = piece_mass(&vfs, path, sc, || g.next_raw(), || poly.next_raw()) else { continue };
            let Some(at) = piece_mass_at(&vfs, path, &base, sc, m) else { continue };
            n += 1;
            let (gi, gc) = (v3(&ub["inertia"]), v3(&ub["com"]));
            let (cw, gcw) = (at.world, v3(&mp["cw"]));
            if cw.map(f32::to_bits) == gcw.map(f32::to_bits) {
                cw_exact += 1;
            } else {
                let e = (0..3).fold(0f32, |w, k| w.max((cw[k] - gcw[k]).abs()));
                if e > cw_worst {
                    cw_worst = e;
                    eprintln!("{name}: world centre {cw:?} game {gcw:?}");
                }
            }
            let bits = |v: [f32; 3]| v.map(f32::to_bits);
            if bits(at.inertia) == bits(gi) {
                exact += 1;
            }
            if bits(at.com) == bits(gc) {
                com_exact += 1;
            }
            let s = gi.iter().fold(0f32, |a, x| a.max(x.abs()));
            let e = (0..3).fold(0f32, |w, k| w.max((at.inertia[k] - gi[k]).abs() / s));
            if e > worst {
                worst = e;
                eprintln!("{name}: inertia {:?} game {gi:?}; com {:?} game {gc:?}", at.inertia, at.com);
            }
        }
        eprintln!("{n} instances: inertia bit for bit {exact}, centre {com_exact}, world centre {cw_exact} (worst {cw_worst:e}); worst rel. {worst:e}");
        assert!(n > 0);
        assert_eq!((exact, com_exact, cw_exact), (n, n, n), "every instance bit for bit");
    }

    /// Run av2k-56988 (13_giant_ogre, record_rigid.js with `mv`): each
    /// volume's world matrix as 0x100766f0 reads it (eVolume +0x20, from
    /// UpdateTransform 0x10091a60) against [`instance_volumes`].
    #[test]
    fn av2k_volume_worlds() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let Ok(text) = std::fs::read_to_string("D:/m2native/target/oracle-recordings/av2k-56988/m2oracle-56988-rigid.jsonl") else { return };
        let rows: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let f = |v: &serde_json::Value| f32::from_bits(v.as_u64().unwrap() as u32);
        let index = m2_render::scene::DefIndex::new(&vfs);
        let mut scale: std::collections::HashMap<String, f32> = Default::default();
        let (mut n, mut exact, mut worst, mut bad_w) = (0, 0, 0f32, 0);
        let mut shape_worst = 0f32;
        for (i, r) in rows.iter().enumerate() {
            if r["ev"] != "brk" || r["j"].is_null() {
                continue;
            }
            let name = r["name"].as_str().unwrap().to_owned();
            let rest = &rows[i + 1..];
            let end = rest.iter().position(|o| o["ev"] == "brk").unwrap_or(rest.len());
            let Some(k) = rest[..end].iter().position(|o| o["ev"] == "mp" && o["e"] == r["e"]) else { continue };
            let m: [f32; 12] = std::array::from_fn(|j| f(&rest[k]["m"][j]));
            let mvs: Vec<&serde_json::Value> = rest[k + 1..end].iter().take_while(|o| o["ev"] == "mv").collect();
            let mv: Vec<[f32; 12]> = mvs.iter().map(|o| std::array::from_fn(|j| f(&o["w"][j]))).collect();
            let Some(path) = index.path(&name) else { continue };
            let sc = *scale.entry(r["e"].as_str().unwrap().to_owned()).or_insert_with(|| (m[6] * m[6] + m[7] * m[7] + m[8] * m[8]).sqrt());
            let mut g = m2_sim::num::Lcg::new(1);
            let mut poly = m2_sim::num::Lcg::new(1);
            let Some(base) = piece_mass(&vfs, path, sc, || g.next_raw(), || poly.next_raw()) else { continue };
            let Some((vols, world)) = instance_volumes(&vfs, path, &base, sc, m) else { continue };
            assert_eq!(world.len(), mv.len(), "{name} volumes");
            // The contact shapes' frames put on the piece give the same
            // volume worlds (`piece_contacts`).
            if base.shapes.len() == mv.len() {
                for ((_, fr), g) in base.shapes.iter().zip(&mv) {
                    let c = pieces::m34_mul(fr, &m);
                    let e = (0..12).fold(0f32, |w, j| w.max((c[j] - g[j]).abs()));
                    shape_worst = shape_worst.max(e);
                }
            } else {
                eprintln!("{name}: {} contact shapes for {} volumes", base.shapes.len(), mv.len());
            }
            for (v, o) in vols.iter().zip(&mvs) {
                let w = f(&o["dens"]) as f64 * f(&o["cub"]) as f64;
                if v.weight != w {
                    bad_w += 1;
                    eprintln!("{name}: weight {} game {} (dens {}, cub {})", v.weight, w, f(&o["dens"]), f(&o["cub"]));
                }
            }
            for (a, b) in world.iter().zip(&mv) {
                n += 1;
                if a.map(f32::to_bits) == b.map(f32::to_bits) {
                    exact += 1;
                } else {
                    let e = (0..12).fold(0f32, |w, j| w.max((a[j] - b[j]).abs()));
                    if e > worst {
                        worst = e;
                        eprintln!("{name}: {a:?}\n  game {b:?}");
                    }
                }
            }
        }
        eprintln!("{n} volumes: {exact} bit for bit, worst {worst:e}; {bad_w} weights differ");
        eprintln!("contact shapes' worlds: largest difference {shape_worst:e}");
        assert!(n > 0);
        assert_eq!((exact, bad_w), (n, 0), "every volume world and weight bit for bit");
    }

    #[test]
    fn the_flip_test_needs_four_quick_flips() {
        let mut p = PieceBody::legacy(0, [0.0; 3]);
        let mut t = 0;
        let mut hit = false;
        for k in 0..4 {
            hit = flip_test(&mut p, 0, if k % 2 == 0 { 1.0 } else { -1.0 }, t);
            t += 20;
        }
        assert!(hit);
        // Slow flips start over.
        let mut p = PieceBody::legacy(0, [0.0; 3]);
        let mut hit = false;
        for k in 0..8 {
            hit |= flip_test(&mut p, 1, if k % 2 == 0 { 1.0 } else { -1.0 }, k * 100);
            flip_test(&mut p, 1, if k % 2 == 0 { 1.0 } else { -1.0 }, k * 100 + 60);
        }
        assert!(!hit);
        // Small components never count.
        assert!(!flip_test(&mut p, 2, 0.04, 0));
    }

    #[test]
    fn a_box_resting_on_another_is_held_up() {
        let pts: Vec<[f32; 3]> = (0..8).map(|i| [if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 }]).collect();
        let m = PieceMass { mass: 300.0, com: [0.0; 3], inertia: [50.0; 3], points: pts.clone(), friction: 10.0, restitution: 0.002, shapes: vec![(m2_sim::solid::Convex::Box([1.0; 3]), [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0])], random: Vec::new() };
        let mk = |z: f32| {
            let mut b = Body { gravity: [0.0, 0.0, -9.81], ang_damp: 2.0, mass: m.mass, inertia: m.inertia, dirty: true, ..Default::default() };
            b.set_world(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, z]);
            b.derive();
            b
        };
        let mut bodies = vec![mk(1.0), mk(3.0)];
        let land = m2_sim::contact::Material { friction: 1.0, restitution: 0.3 };
        let vol = m2_sim::contact::Material { friction: 10.0, restitution: 0.002 };
        let dirs = m2_sim::solid::directions();
        let mut touched = 0;
        for _ in 0..20 {
            let mut list = Vec::new();
            for k in 0..2 {
                let w = bodies[k].world();
                let wp: Vec<[f32; 3]> = pts.iter().map(|q| [q[0] + w[9], q[1] + w[10], q[2] + w[11]]).collect();
                let gc = m2_sim::rigid::ground_contacts(&wp, |_, _| 0.0, |_, _| [0.0, 0.0, 1.0]);
                for g in &gc {
                    list.push(m2_sim::contact::ground(&mut bodies, k, g, land, vol));
                }
            }
            let cs = piece_contacts(bodies[0].world(), bodies[1].world(), &m, &m, &dirs);
            touched += cs.len();
            for (p, n, d, e) in cs {
                list.push(m2_sim::contact::Contact::new(&mut bodies, [Some(0), Some(1)], p, n, d, 0.0, e));
            }
            m2_sim::contact::quant(list, &mut bodies, 0.05);
            for b in &mut bodies {
                b.integrate(0.05);
            }
        }
        assert!(touched > 0);
        // A second of contacts: without them the top box would fall through
        // the lower one to the ground (z 1). (One point a volume pair, as the game makes: left
        // longer, the top box tips off.)
        assert!(bodies[1].pos[2] > 2.5, "{:?}", bodies[1].pos);
    }

    #[test]
    fn a_box_falls_and_settles_on_flat_land() {
        let h = 0.5f32;
        let pts: Vec<[f32; 3]> = (0..8).map(|i| [if i & 1 == 0 { -h } else { h }, if i & 2 == 0 { -h } else { h }, if i & 4 == 0 { -h } else { h }]).collect();
        let m = PieceMass { mass: 300.0, com: [0.0; 3], inertia: [50.0; 3], points: pts.clone(), friction: 10.0, restitution: 0.002, shapes: Vec::new(), random: Vec::new() };
        let mut b = break_body(&m, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 3.0], [0.0; 3], None, 0.05);
        let land = m2_sim::contact::Material { friction: 1.0, restitution: 0.3 };
        let vol = m2_sim::contact::Material { friction: 10.0, restitution: 0.002 };
        for _ in 0..200 {
            let w = b.world();
            let wp: Vec<[f32; 3]> = pts.iter().map(|q| [q[0] + w[9], q[1] + w[10], q[2] + w[11]]).collect();
            let gc = m2_sim::rigid::ground_contacts(&wp, |_, _| 0.0, |_, _| [0.0, 0.0, 1.0]);
            let mut bodies = [b];
            let list: Vec<_> = gc.iter().map(|g| m2_sim::contact::ground(&mut bodies, 0, g, land, vol)).collect();
            m2_sim::contact::quant(list, &mut bodies, 0.05);
            bodies[0].integrate(0.05);
            b = bodies[0];
        }
        assert!((b.pos[2] - h).abs() < 0.1, "{:?}", b.pos);
        assert!(b.vel.iter().all(|v| v.abs() < 0.1), "{:?}", b.vel);
    }
}
