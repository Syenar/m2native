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
//! * Each quant: the volumes' boundary points under the land make ground
//!   contacts (SimulateBody 0x10075eb0, `rigid::ground_contacts`) with the
//!   land's and the volume's materials, the contact quant solves them
//!   (0x10071210), every body integrates (0x10073430).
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
//! [I]: the impulse's size ([`HIT_IMPULSE`]: av2i's falls gave 1303.2 for
//! the partial breaks and 1029.9 for the collapse, the same J for every
//! piece of a fall, along the attacker's facing, z 0; its source is not
//! traced); the land's material (the Dummy's: `ground` is not in
//! materials.set); contacts between pieces are not made (in av2i 892 of
//! 9,460 contacts were body-body, friction 0 and restitution 0.002 [R]);
//! the order of the steps within the quant; a polyhedron volume's points
//! (drawn when the game loads the model, not modelled) come from a
//! private generator.

use m2_game::buildings::pieces::{self, MassVolume, Physics, Shape};
use m2_sim::rigid::Body;
use serde::{Deserialize, Serialize};

/// The impulse a hit gives a breaking piece, along the hit direction [I:
/// av2h-32640's falls on map 13 gave 1303, 1030, 1123 and 640 along the
/// giant ogre's facing; 0x548fc0 passes its damage message's +0x30, not
/// traced to its source].
pub const HIT_IMPULSE: f32 = 1030.0;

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
}

impl PieceBody {
    /// A piece from a save before STATE_VERSION 51: it rests at `t` where
    /// the straight fall put it.
    pub fn legacy(t: i64, at: [f32; 3]) -> PieceBody {
        PieceBody { owner: 0, index: u32::MAX, def: String::new(), body: None, broke: t, start: [0.0; 12], flips: [0; 6], until: [0; 6], rested: None, rest_at: Some(t), at }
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
    let (mut vols, mut points) = (Vec::new(), Vec::new());
    let mut material = def.default_material.clone();
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let Some(mut shape) = Shape::of(v) else { continue };
        let bone = v.children().find(|c| c.name.eq_ignore_ascii_case("bone")).and_then(|c| c.value(0)).and_then(m2_sdl::Value::as_str).unwrap_or("");
        let bw = sk.find(bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
        let frame = super::defs::volume_frame(v).then(&bw).then(&k);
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
        vols.push(MassVolume { rows: frame.rows, pos: frame.pos, weight: density * shape.cubature(), points: pts });
    }
    let mass = def.mass.unwrap_or(1.0);
    let m = pieces::mass_props(&vols, mass)?;
    let Physics { friction, restitution } = material.as_deref().map_or(pieces::DUMMY, |t| mats.physics(t));
    Some(PieceMass { mass, com: m.com, inertia: m.inertia, points, friction, restitution })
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

impl super::World {
    /// The pieces' quant: ground contacts, the contact quant, every body's
    /// step, then each piece extender's rest test and draw. Old saves'
    /// pieces rest when their straight fall lands.
    pub(super) fn piece_bodies_quant(&mut self) {
        let now = self.now();
        let dt = self.clock.delta as f32;
        if dt > 0.0 {
            let idx: Vec<usize> = (0..self.piece_bodies.len()).filter(|&i| self.piece_bodies[i].body.is_some()).collect();
            let mut bodies: Vec<Body> = idx.iter().map(|&i| self.piece_bodies[i].body.unwrap()).collect();
            let mut list = Vec::new();
            for (k, &i) in idx.iter().enumerate() {
                let p = &self.piece_bodies[i];
                let Some(m) = self.piece_mass.get(&p.def) else { continue };
                let w = bodies[k].world();
                let pts: Vec<[f32; 3]> = m.points.iter().map(|q| [q[0] * w[0] + q[1] * w[3] + q[2] * w[6] + w[9], q[0] * w[1] + q[1] * w[4] + q[2] * w[7] + w[10], q[0] * w[2] + q[1] * w[5] + q[2] * w[8] + w[11]]).collect();
                let gc = m2_sim::rigid::ground_contacts(&pts, |x, y| self.ground(m2_sim::loco::V2::new(x, y)), |x, y| {
                    let (nx, ny) = self.normal(m2_sim::loco::V2::new(x, y));
                    [nx, ny, (1.0 - nx * nx - ny * ny).max(0.0).sqrt()]
                });
                let vol = m2_sim::contact::Material { friction: m.friction, restitution: m.restitution };
                let land = m2_sim::contact::Material { friction: pieces::DUMMY.friction, restitution: pieces::DUMMY.restitution };
                for g in &gc {
                    list.push(m2_sim::contact::ground(&mut bodies, k, g, land, vol));
                }
            }
            m2_sim::contact::quant(list, &mut bodies, dt);
            for (k, &i) in idx.iter().enumerate() {
                bodies[k].integrate(dt);
                let p = &mut self.piece_bodies[i];
                p.body = Some(bodies[k]);
                p.at = bodies[k].pos;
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
    fn a_box_falls_and_settles_on_flat_land() {
        let h = 0.5f32;
        let pts: Vec<[f32; 3]> = (0..8).map(|i| [if i & 1 == 0 { -h } else { h }, if i & 2 == 0 { -h } else { h }, if i & 4 == 0 { -h } else { h }]).collect();
        let m = PieceMass { mass: 300.0, com: [0.0; 3], inertia: [50.0; 3], points: pts.clone(), friction: 10.0, restitution: 0.002 };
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
