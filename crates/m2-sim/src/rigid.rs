//! Rigid bodies (scene.dll `xEntity::xPhysics::eRigidBody`), the integrator
//! the game uses for building pieces. Read through REA from scene.dll
//! (decompiles plus the instruction listings), cited by address. Field names
//! give the body offset they stand for.
//!
//! Precision: the quants run the x87 at 53-bit precision (docs/simulation.md),
//! so register values are f64 here and every `fstp dword` is a round to f32
//! (`st`). The additions keep the listing's order, which is not always the
//! decompiler's: three-term sums are written as the listing adds them.
//! `fsin`/`fcos`/`f2xm1`/`acos` come from the pure-Rust `libm` crate, never
//! std (whose platform libm differs between systems and would break
//! lockstep) [I]: within an f64 ulp of the x87, which rarely changes an f32
//! result. `sqrt` is IEEE correctly rounded everywhere.
//!
//! Not here yet: contacts (`SimulateBody` 0x10075eb0's ground points, the
//! contact list and its solver 0x10078fd0), which reach the body only through
//! `imp_lin` / `imp_ang` and `force_base` / `torque_base`.
//!
//! The 0.08 s timer SimulateBody polls (0x10013410, first deadline
//! 0x10013300: one synced draw, `r24 * period * 2^-24 * -1000` chopped) is
//! `timers::Periodic` with period 0.08 [O].

// Index loops mirror the listing's per-axis code; `!(a < b)` keeps the x87
// compare's NaN behaviour.
#![allow(clippy::needless_range_loop, clippy::neg_cmp_op_on_partial_ord, clippy::manual_clamp)]

use crate::num::st;

/// `eRigidBody` fields used by the integrator.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct Body {
    /// +0x08 gravity acceleration.
    pub gravity: [f32; 3],
    /// +0x18 linear damping time (s; 0 = none).
    pub lin_damp: f32,
    /// +0x1c angular damping time (s; 0 = none).
    pub ang_damp: f32,
    /// +0x20 centre of mass, world.
    pub pos: [f32; 3],
    /// +0x30 orientation, w x y z.
    pub quat: [f32; 4],
    /// +0x40 linear velocity.
    pub vel: [f32; 3],
    /// +0x50 angular velocity, world.
    pub ang: [f32; 3],
    /// +0x60 mean acceleration of the last step.
    pub acc: [f32; 3],
    /// +0x70 angular velocity change of the last step.
    pub dang: [f32; 3],
    /// +0x80 mass.
    pub mass: f32,
    /// +0x84 principal moments of inertia.
    pub inertia: [f32; 3],
    /// +0x94 world inertia (3 rows of a 16-byte-stride matrix).
    pub iw: [[f32; 3]; 3],
    /// +0xc4 its inverse.
    pub iw_inv: [[f32; 3]; 3],
    /// +0xf4 rotation rows (row-vector convention: world = local * rot).
    pub rot: [[f32; 3]; 3],
    /// +0x124 force this step, world.
    pub force: [f32; 3],
    /// +0x134 torque this step, world.
    pub torque: [f32; 3],
    /// +0x144 standing force, world.
    pub force_base: [f32; 3],
    /// +0x154 standing torque, world.
    pub torque_base: [f32; 3],
    /// +0x164 standing force, body frame (used when `local_force`).
    pub force_local: [f32; 3],
    /// +0x174 standing torque, body frame (used when `local_torque`).
    pub torque_local: [f32; 3],
    /// +0x184 linear impulse to apply before the next step.
    pub imp_lin: [f32; 3],
    /// +0x194 angular impulse to apply before the next step.
    pub imp_ang: [f32; 3],
    /// +0x1a4
    pub local_force: bool,
    /// +0x1a8
    pub local_torque: bool,
    /// +0x1ac orientation or velocity set from outside: renormalise first.
    pub dirty: bool,
    /// +0x1b0 touched by a contact since the last step (set by the
    /// `eContact` constructor 0x10070a80): the next step is
    /// [`Body::euler`], not [`Body::rk4`].
    #[serde(default)]
    pub contact: bool,
    /// +0x1b4 centre of mass in the model frame.
    pub com: [f32; 3],
    /// +0x1c0 time since the last rest check.
    pub rest_t: f32,
    /// +0x1c4 the world matrix at the last rest check (rows, then translation).
    pub rest_m: [f32; 12],
    /// +0x1f4 at rest (set by the check every 0.6 s).
    pub stable: bool,
    /// +0x1f5 never rest.
    pub no_rest: bool,
    /// +0x1f8 per-axis weights of the turned angle in the rest check.
    pub rest_w: [f32; 3],
}

/// 0x101a9f04 / 0x101a9f08 / 0x101a9f0c (.data, read only): the rest check
/// interval, its distance per 0.02 s and its angle per 0.02 s.
pub const REST_EVERY: f32 = 0.6;
pub const REST_MOVE: f32 = 0.05;
pub const REST_TURN: f32 = 0.05;

fn f(x: f32) -> f64 {
    x as f64
}

/// 0x10079b60: normalise; an all-zero quaternion gets w = 1 (only w is set).
pub fn quat_normalize(q: &mut [f32; 4]) {
    if q[0] == 0.0 && q[1] == 0.0 && q[2] == 0.0 && q[3] == 0.0 {
        q[0] = 1.0;
        return;
    }
    let s = ((f(q[2]) * f(q[2]) + f(q[3]) * f(q[3])) + f(q[1]) * f(q[1])) + f(q[0]) * f(q[0]);
    let inv = 1.0 / libm::sqrt(s);
    for c in q.iter_mut() {
        *c = st(f(*c) * inv);
    }
}

/// 0x1007c8f0: the quaternion (w x y z, w negated as the game keeps it)
/// of a rotation's rows `m` (row major; a scaled matrix gives a scaled
/// quaternion, which the caller normalises).
pub fn quat_from_rows(m: &[f32; 9]) -> [f32; 4] {
    let m = m.map(f);
    let t = m[4] + m[8] + m[0];
    if 0.0 < t {
        let r = libm::sqrt(st(t) as f64 + 1.0);
        let k = 0.5 / r;
        return [st(r * -0.5), st((m[7] - m[5]) * k), st((m[2] - m[6]) * k), st((m[3] - m[1]) * k)];
    }
    let mut i = (m[0] < m[4]) as usize;
    if m[i * 4] < m[8] {
        i = 2;
    }
    match i {
        0 => {
            let r = libm::sqrt((m[0] - (m[4] + m[8])) + 1.0);
            let k = 0.5 / r;
            [st(-((m[7] - m[5]) * k)), st(r * 0.5), st((m[3] + m[1]) * k), st((m[6] + m[2]) * k)]
        }
        1 => {
            let r = libm::sqrt((m[4] - (m[0] + m[8])) + 1.0);
            let k = 0.5 / r;
            [st(-((m[2] - m[6]) * k)), st((m[3] + m[1]) * k), st(r * 0.5), st((m[7] + m[5]) * k)]
        }
        _ => {
            let r = libm::sqrt((m[8] - (m[4] + m[0])) + 1.0);
            let k = 0.5 / r;
            [st(-((m[3] - m[1]) * k)), st((m[6] + m[2]) * k), st((m[7] + m[5]) * k), st(r * 0.5)]
        }
    }
}

/// 0x10079be0: `d * q` (Hamilton product, d first).
pub fn quat_mul(d: &[f32; 4], q: &[f32; 4]) -> [f32; 4] {
    let (d0, d1, d2, d3) = (f(d[0]), f(d[1]), f(d[2]), f(d[3]));
    let (q0, q1, q2, q3) = (f(q[0]), f(q[1]), f(q[2]), f(q[3]));
    [
        st(((d0 * q0 - q1 * d1) - q2 * d2) - q3 * d3),
        st(((q3 * d2 - q2 * d3) + d1 * q0) + q1 * d0),
        st(((q1 * d3 - q3 * d1) + d2 * q0) + q2 * d0),
        st(((q2 * d1 - q1 * d2) + d3 * q0) + q3 * d0),
    ]
}

/// 0x10079d20: turn `q` by angular velocity `w` over `dt`: the half angle
/// `dt * |w| * 0.5`, its cosine stored, `sin / |w|` kept in the register.
pub fn quat_step(w: &[f32; 3], q: &mut [f32; 4], dt: f32) {
    let len = ((f(w[0]) * f(w[0]) + f(w[1]) * f(w[1])) + f(w[2]) * f(w[2])).sqrt();
    if len == 0.0 {
        return;
    }
    let a = f(dt) * len * 0.5;
    let k = libm::sin(a) / len;
    let d = [st(libm::cos(a)), st(f(w[0]) * k), st(k * f(w[1])), st(k * f(w[2]))];
    *q = quat_mul(&d, q);
}

/// 0x10079c60: rotation rows from a quaternion.
pub fn quat_rows(q: &[f32; 4]) -> [[f32; 3]; 3] {
    let (w, x, y, z) = (f(q[0]), f(q[1]), f(q[2]), f(q[3]));
    [
        [st((w * w + x * x) * 2.0 - 1.0), st((w * z + y * x) * 2.0), st((z * x - w * y) * 2.0)],
        [st((y * x - w * z) * 2.0), st((y * y + w * w) * 2.0 - 1.0), st((w * x + z * y) * 2.0)],
        [st((w * y + z * x) * 2.0), st((z * y - w * x) * 2.0), st((z * z + w * w) * 2.0 - 1.0)],
    ]
}

/// 0x10079db0: inverse of a symmetric 3x3 (reads the upper triangle).
pub fn sym_inverse(m: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let (a, b, c) = (f(m[0][0]), f(m[0][1]), f(m[0][2]));
    let (d, e, g) = (f(m[1][1]), f(m[1][2]), f(m[2][2]));
    let bb = b * b;
    let cc = c * c;
    let ec = e * c;
    let aa = d * g - e * e;
    let det = ((ec * b + ec * b) - (d * cc + bb * g)) + a * aa;
    let inv = 1.0 / det;
    let p1 = st((ec - g * b) * inv);
    let p2 = st((e * b - d * c) * inv);
    let p6 = st((c * b - a * e) * inv);
    [[st(aa * inv), p1, p2], [p1, st((a * g - cc) * inv), p6], [p2, p6, st((d * a - bb) * inv)]]
}

/// A ground contact of `SimulateBody` (0x10075eb0): the 32-byte record of
/// the list at 0x101b0988 without its volume pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundContact {
    /// The volume's contact point, world.
    pub point: [f32; 3],
    /// The land normal under it.
    pub normal: [f32; 3],
    /// How far the point is under the land plane (> 0).
    pub depth: f32,
}

/// `SimulateBody`'s ground test for each contact point (0x10076040 to
/// 0x10076203): the plane through `(x, y, altitude(x, y))` with the land
/// normal there, `D = -((n1 y + n2 alt) + n0 x)` stored; then geometry.dll
/// `Intersecting(plane, point)` (0x10018c50):
/// `d = ((n0 px + n1 py) + pz n2) + D` stored, a contact when `d < 0`, depth `-d`. The water test and the
/// approach-speed bookkeeping (FUN_10075c00, used for the ground-hit
/// events) are not here.
pub fn ground_contacts(
    points: &[[f32; 3]],
    altitude: impl Fn(f32, f32) -> f32,
    normal: impl Fn(f32, f32) -> [f32; 3],
) -> Vec<GroundContact> {
    let mut out = Vec::new();
    for p in points {
        let alt = altitude(p[0], p[1]);
        let n = normal(p[0], p[1]);
        let d_plane = st(-((f(n[1]) * f(p[1]) + f(n[2]) * f(alt)) + f(n[0]) * f(p[0])));
        let d = st(((f(n[0]) * f(p[0]) + f(n[1]) * f(p[1])) + f(p[2]) * f(n[2])) + f(d_plane));
        if d < 0.0 {
            out.push(GroundContact { point: *p, normal: n, depth: -d });
        }
    }
    out
}

impl Body {
    /// 0x1007b270: rotation, world inertia and its inverse from `quat`.
    pub fn derive(&mut self) {
        self.rot = quat_rows(&self.quat);
        let r = self.rot.map(|row| row.map(f));
        let (i0, i1, i2) = (f(self.inertia[0]), f(self.inertia[1]), f(self.inertia[2]));
        for k in 0..3 {
            self.iw[k][k] = st((i0 * r[0][k] * r[0][k] + i1 * r[1][k] * r[1][k]) + i2 * r[2][k] * r[2][k]);
        }
        let d21 = i2 - i1;
        let d20 = i2 - i0;
        let o01 = st(-(r[1][1] * r[1][0] * d21 + d20 * r[0][0] * r[0][1]));
        let a = d21 * r[1][2];
        let b = r[0][2] * d20;
        let o12 = st(-(r[1][1] * a + b * r[0][1]));
        let o02 = st(-(b * r[0][0] + r[1][0] * a));
        self.iw[0][1] = o01;
        self.iw[1][0] = o01;
        self.iw[1][2] = o12;
        self.iw[2][1] = o12;
        self.iw[0][2] = o02;
        self.iw[2][0] = o02;
        self.iw_inv = sym_inverse(&self.iw);
    }

    /// 0x1007b600: angular acceleration `iw_inv * ((iw w) x w + torque)`.
    fn ang_acc(&self) -> [f32; 3] {
        let w = self.ang.map(f);
        let m = self.iw.map(|r| r.map(f));
        let n = self.iw_inv.map(|r| r.map(f));
        let l1 = (m[1][1] * w[1] + m[0][1] * w[0]) + w[2] * m[1][2];
        let l2 = (m[2][2] * w[2] + m[0][2] * w[0]) + m[1][2] * w[1];
        let l0 = (m[0][0] * w[0] + m[0][2] * w[2]) + m[0][1] * w[1];
        let x = (w[2] * l1 - l2 * w[1]) + f(self.torque[0]);
        let y = (l2 * w[0] - w[2] * l0) + f(self.torque[1]);
        let z = (l0 * w[1] - l1 * w[0]) + f(self.torque[2]);
        [
            st((n[0][0] * x + n[0][2] * z) + n[0][1] * y),
            st((n[1][1] * y + n[0][1] * x) + n[1][2] * z),
            st((z * n[2][2] + x * n[0][2]) + y * n[1][2]),
        ]
    }

    /// 0x1007b700: linear and angular acceleration of the current state,
    /// with exact exponential damping over `dt`.
    fn accel(&self, dt: f32) -> ([f32; 3], [f32; 3]) {
        let mut t = self.ang_acc();
        let dtx = f(dt);
        let damp = |tau: f32| {
            let x = (-1.0 / f(tau)) * dtx * std::f64::consts::LOG2_E;
            let n = libm::rint(x);
            let e = libm::exp2(x - n) * libm::exp2(n);
            (1.0 - e) * (-1.0 / dtx)
        };
        if 0.0 < self.ang_damp {
            let k = damp(self.ang_damp);
            for i in 0..3 {
                t[i] = st(f(self.ang[i]) * k + f(t[i]));
            }
        }
        let invm = 1.0 / f(self.mass);
        let mut a = [0.0; 3];
        if 0.0 < self.lin_damp {
            let k = damp(self.lin_damp);
            let tau = f(self.lin_damp);
            for i in 0..3 {
                a[i] = st((f(self.vel[i]) - (f(self.force[i]) * invm + f(self.gravity[i])) * tau) * k);
            }
        } else {
            for i in 0..3 {
                a[i] = st(f(self.force[i]) * invm + f(self.gravity[i]));
            }
        }
        (a, t)
    }

    /// 0x1007b820: apply and clear the impulses.
    fn apply_impulses(&mut self) {
        let r = self.rot.map(|row| row.map(f));
        let j = self.imp_ang.map(f);
        let s0 = (r[0][1] * j[1] + r[0][2] * j[2]) + r[0][0] * j[0];
        let s1 = (r[1][1] * j[1] + r[1][2] * j[2]) + r[1][0] * j[0];
        let s2 = (r[2][1] * j[1] + r[2][2] * j[2]) + r[2][0] * j[0];
        let u = [s0 / f(self.inertia[0]), s1 / f(self.inertia[1]), s2 / f(self.inertia[2])];
        for k in 0..3 {
            let dw = (r[2][k] * u[2] + r[1][k] * u[1]) + r[0][k] * u[0];
            self.ang[k] = st(dw + f(self.ang[k]));
        }
        let invm = 1.0 / f(self.mass);
        for k in 0..3 {
            self.vel[k] = st(f(self.imp_lin[k]) * invm + f(self.vel[k]));
        }
        self.imp_lin = [0.0; 3];
        self.imp_ang = [0.0; 3];
    }

    /// 0x1007a6f0 / 0x1007af20: next step's force and torque from the
    /// standing ones (body-frame parts turned to world).
    fn reload_forces(&mut self) {
        let r = self.rot.map(|row| row.map(f));
        let turn = |base: [f32; 3], l: [f32; 3], on: bool| -> [f32; 3] {
            if !on {
                return base;
            }
            let l = l.map(f);
            [
                st(((r[2][0] * l[2] + r[1][0] * l[1]) + l[0] * r[0][0]) + f(base[0])),
                st(((r[0][1] * l[0] + r[2][1] * l[2]) + r[1][1] * l[1]) + f(base[1])),
                st(((r[0][2] * l[0] + r[2][2] * l[2]) + r[1][2] * l[1]) + f(base[2])),
            ]
        };
        self.force = turn(self.force_base, self.force_local, self.local_force);
        self.torque = turn(self.torque_base, self.torque_local, self.local_torque);
    }

    fn settle(&mut self) {
        quat_normalize(&mut self.quat);
        self.derive();
        self.dirty = false;
    }

    /// 0x1007ba90: one RK4 step. `impulses_done` is the second argument
    /// (Integrate passes 0: apply the impulses first).
    pub fn rk4(&mut self, dt: f32, impulses_done: bool) {
        if self.dirty {
            self.settle();
        }
        if !impulses_done {
            self.apply_impulses();
        }
        if dt == 0.0 {
            self.settle();
            return;
        }
        let q0 = self.quat;
        let p0 = self.pos.map(f);
        let w0 = self.ang;
        let v0 = self.vel;
        let dtx = f(dt);
        let scale = |a: [f32; 3]| a.map(|x| st(f(x) * dtx));
        let half = st(dtx * 0.5);

        let (a1, t1) = self.accel(dt);
        let (a1, t1) = (scale(a1), scale(t1));
        self.quat = q0;
        quat_step(&w0, &mut self.quat, half);
        for i in 0..3 {
            self.pos[i] = st(f(half) * f(v0[i]) + p0[i]);
            self.ang[i] = st(f(t1[i]) * 0.5 + f(w0[i]));
            self.vel[i] = st(f(a1[i]) * 0.5 + f(v0[i]));
        }
        self.settle();
        let (w1, v1) = (self.ang, self.vel);

        let (a2, t2) = self.accel(dt);
        let (a2, t2) = (scale(a2), scale(t2));
        self.quat = q0;
        quat_step(&w1, &mut self.quat, half);
        for i in 0..3 {
            self.pos[i] = st(f(v1[i]) * dtx * 0.5 + p0[i]);
            self.ang[i] = st(f(t2[i]) * 0.5 + f(w0[i]));
            self.vel[i] = st(f(a2[i]) * 0.5 + f(v0[i]));
        }
        self.settle();
        let (w2, v2) = (self.ang, self.vel);

        let (a3, t3) = self.accel(dt);
        let (a3, t3) = (scale(a3), scale(t3));
        self.quat = q0;
        quat_step(&w2, &mut self.quat, dt);
        for i in 0..3 {
            self.pos[i] = st(f(v2[i]) * dtx + p0[i]);
            self.ang[i] = st(f(t3[i]) + f(w0[i]));
            self.vel[i] = st(f(a3[i]) + f(v0[i]));
        }
        self.settle();

        let (a4, t4) = self.accel(dt);
        let (a4, t4) = (scale(a4), scale(t4));
        self.quat = q0;
        let c = 0.16666667f32 as f64;
        let wq = [0, 1, 2].map(|i| st(((f(t3[i]) + f(t2[i])) + f(t1[i])) * c + f(w0[i])));
        quat_step(&wq, &mut self.quat, dt);
        let inv_dt = 1.0 / dtx;
        for i in 0..3 {
            self.pos[i] = st((((f(a3[i]) + f(a2[i])) + f(a1[i])) * c + f(v0[i])) * dtx + p0[i]);
            let fw = (((f(t3[i]) + f(t2[i])) * 2.0 + f(t4[i])) + f(t1[i])) * c;
            self.ang[i] = st(fw + f(w0[i]));
            self.dang[i] = st(fw);
            let fv = (((f(a3[i]) + f(a2[i])) * 2.0 + f(a4[i])) + f(a1[i])) * c;
            self.vel[i] = st(fv + f(v0[i]));
            self.acc[i] = st(fv * inv_dt);
        }
        self.settle();
        self.reload_forces();
    }

    /// 0x1007b980 (`eRigidBody` vtable 0x1011e320 slot 0): the
    /// semi-implicit Euler step `Integrate` takes for a body in contact.
    /// The accelerations go straight to `acc` / `dang` (unscaled); spin,
    /// then velocity, then position (from the new velocity) step by `dt`.
    pub fn euler(&mut self, dt: f32, impulses_done: bool) {
        if self.dirty {
            self.settle();
        }
        if !impulses_done {
            self.apply_impulses();
        }
        if dt != 0.0 {
            let (a, t) = self.accel(dt);
            self.acc = a;
            self.dang = t;
            let dtx = f(dt);
            for i in 0..3 {
                self.ang[i] = st(f(t[i]) * dtx + f(self.ang[i]));
            }
            for i in 0..3 {
                self.vel[i] = st(f(a[i]) * dtx + f(self.vel[i]));
            }
            for i in 0..3 {
                self.pos[i] = st(f(self.vel[i]) * dtx + f(self.pos[i]));
            }
            let w = self.ang;
            quat_step(&w, &mut self.quat, dt);
            self.reload_forces();
        }
        self.settle();
    }

    /// 0x100733a0: the model's world matrix (rows, then translation).
    /// The position is the body's virtual +0x18, taken as `pos` [I].
    pub fn world(&self) -> [f32; 12] {
        let r = self.rot;
        let m = [r[0][0], r[0][1], r[0][2], r[1][0], r[1][1], r[1][2], r[2][0], r[2][1], r[2][2]].map(f);
        let n = self.com.map(|c| -f(c));
        [
            r[0][0],
            r[0][1],
            r[0][2],
            r[1][0],
            r[1][1],
            r[1][2],
            r[2][0],
            r[2][1],
            r[2][2],
            st(((m[3] * n[1] + m[6] * n[2]) + m[0] * n[0]) + f(self.pos[0])),
            st(((m[1] * n[0] + m[4] * n[1]) + m[7] * n[2]) + f(self.pos[1])),
            st(((m[2] * n[0] + m[5] * n[1]) + m[8] * n[2]) + f(self.pos[2])),
        ]
    }

    /// eRigidBody::SetWorld (0x10073180): the centre of mass through the
    /// entity matrix `m` (rows, then translation) is the position
    /// (0x100282f0 + translation, 0x1007a110), the rows' quaternion
    /// normalised the orientation (0x1007a0a0: 0x1007c8f0, 0x10079b60,
    /// dirty) [O].
    pub fn set_world(&mut self, m: &[f32; 12]) {
        let c = self.com.map(f);
        let r = m.map(f);
        self.pos = [
            st(st(c[0] * r[0] + r[6] * c[2] + r[3] * c[1]) as f64 + r[9]),
            st(st(r[7] * c[2] + r[1] * c[0] + r[4] * c[1]) as f64 + r[10]),
            st(st(r[8] * c[2] + r[2] * c[0] + r[5] * c[1]) as f64 + r[11]),
        ];
        let mut q = quat_from_rows(&[m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]]);
        quat_normalize(&mut q);
        self.quat = q;
        self.dirty = true;
        self.stable = false;
    }

    /// eRigidBody::ImpulsiveForce (0x100730c0): add `j` to the linear
    /// impulse [O].
    pub fn impulse(&mut self, j: [f32; 3]) {
        self.imp_lin = [st(f(j[0]) + f(self.imp_lin[0])), st(f(self.imp_lin[1]) + f(j[1])), st(f(self.imp_lin[2]) + f(j[2]))];
    }

    /// eRigidBody::ImpulsiveForceAtPoint (0x100730d0): `j` to the linear
    /// impulse, `(p - pos) × j` to the angular one [O].
    pub fn impulse_at(&mut self, j: [f32; 3], p: [f32; 3]) {
        self.impulse(j);
        let d = [f(p[0]) - f(self.pos[0]), f(p[1]) - f(self.pos[1]), f(p[2]) - f(self.pos[2])];
        let j = j.map(f);
        self.imp_ang = [
            st(f(self.imp_ang[0]) + (d[1] * j[2] - d[2] * j[1])),
            st(f(self.imp_ang[1]) + (j[0] * d[2] - d[0] * j[2])),
            st((d[0] * j[1] - j[0] * d[1]) + f(self.imp_ang[2])),
        ];
    }

    /// 0x10073430 `Integrate`: clamp speed to 250 and spin to a quarter
    /// turn per step, step, then every 0.6 s compare the world matrix with
    /// the last check's to set `stable`.
    pub fn integrate(&mut self, dt: f32) {
        let v = self.vel.map(f);
        let s = (v[0] * v[0] + v[2] * v[2]) + v[1] * v[1];
        if 62500.0 < s {
            let k = 250.0 / libm::sqrt(s);
            self.vel = [st(v[0] * k), st(v[1] * k), st(k * v[2])];
        }
        self.dirty = true;
        let w = self.ang.map(f);
        let lim = (0.25 / f(dt)) * f(6.2831855f32);
        let s = (w[0] * w[0] + w[2] * w[2]) + w[1] * w[1];
        if lim * lim < s {
            let k = lim / libm::sqrt(s);
            self.ang = [st(w[0] * k), st(w[1] * k), st(k * w[2])];
        }
        // 0x10073568: a body a contact touched takes the vtable step.
        if self.contact {
            self.euler(dt, false);
        } else {
            self.rk4(dt, false);
        }
        self.contact = false;
        // The sum stays in the register: the test and the subtraction use it.
        let t = f(self.rest_t) + f(dt);
        self.rest_t = st(t);
        if !(f(REST_EVERY) < t) {
            return;
        }
        self.rest_t = st(t - f(REST_EVERY));
        let r50 = f(dt) * 50.0;
        let fac = if 1.0 < r50 { st(r50) } else { 1.0 };
        let m = self.world();
        let o = &self.rest_m;
        let dx = f(o[9]) - f(m[9]);
        let dy = f(o[10]) - f(m[10]);
        let dz = f(o[11]) - f(m[11]);
        let disp = st((dz * dz + dy * dy) + dx * dx);
        let angle = |k: usize| {
            let dot = st((f(o[k + 1]) * f(m[k + 1]) + f(o[k + 2]) * f(m[k + 2])) + f(o[k]) * f(m[k]));
            let c = if dot < -1.0 { -1.0 } else if 1.0 < dot { 1.0 } else { dot };
            libm::acos(f(c))
        };
        let a0 = st(angle(0) * f(self.rest_w[0]));
        let a1 = st(angle(3) * f(self.rest_w[1]));
        let a2x = angle(6) * f(self.rest_w[2]);
        let a2 = st(a2x);
        let mut max = if a0 < a1 { a1 } else { a0 };
        if (max as f64) < a2x {
            max = a2;
        }
        let lin = f(REST_MOVE) * f(fac);
        self.stable = lin * lin > f(disp) && f(fac) * f(REST_TURN) > f(max) && !self.no_rest;
        self.rest_m = m;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Body {
        let mut b = Body { mass: 2.0, inertia: [1.0, 1.5, 2.0], quat: [1.0, 0.0, 0.0, 0.0], rest_w: [1.0; 3], ..Default::default() };
        b.derive();
        b
    }

    #[test]
    fn quaternion_helpers() {
        let mut q = [0.0; 4];
        quat_normalize(&mut q);
        assert_eq!(q, [1.0, 0.0, 0.0, 0.0]);
        let mut q = [2.0, 0.0, 0.0, 0.0];
        quat_normalize(&mut q);
        assert_eq!(q, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(quat_mul(&[1.0, 0.0, 0.0, 0.0], &[0.5, 0.5, 0.5, 0.5]), [0.5, 0.5, 0.5, 0.5]);
        // A quarter turn about z: x goes to y in the row convention.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let r = quat_rows(&[h, 0.0, 0.0, h]);
        assert!((r[0][1] - 1.0).abs() < 1e-6 && r[0][0].abs() < 1e-6 && (r[2][2] - 1.0).abs() < 1e-6);
        // Spin about z at pi rad/s for 0.5 s is the same quarter turn.
        let mut q = [1.0, 0.0, 0.0, 0.0];
        quat_step(&[0.0, 0.0, std::f32::consts::PI], &mut q, 0.5);
        assert!((q[0] - h).abs() < 1e-6 && (q[3] - h).abs() < 1e-6);
    }

    #[test]
    fn symmetric_inverse() {
        let m = [[3.0, 0.5, 0.25], [0.5, 2.0, 0.125], [0.25, 0.125, 1.5]];
        let n = sym_inverse(&m);
        for i in 0..3 {
            for j in 0..3 {
                let p: f32 = (0..3).map(|k| m[i][k] * n[k][j]).sum();
                assert!((p - if i == j { 1.0 } else { 0.0 }).abs() < 1e-6, "{i}{j} {p}");
            }
        }
    }

    #[test]
    fn world_inertia_follows_the_rotation() {
        let mut b = cube();
        assert_eq!(b.iw, [[1.0, 0.0, 0.0], [0.0, 1.5, 0.0], [0.0, 0.0, 2.0]]);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        b.quat = [h, 0.0, 0.0, h];
        b.derive();
        assert!((b.iw[0][0] - 1.5).abs() < 1e-6 && (b.iw[1][1] - 1.0).abs() < 1e-6, "{:?}", b.iw);
        assert!((b.iw_inv[0][0] - 1.0 / 1.5).abs() < 1e-6);
    }

    #[test]
    fn free_fall_is_exact_for_constant_acceleration() {
        let mut b = cube();
        b.gravity = [0.0, -9.8, 0.0];
        b.vel = [1.0, 2.0, 0.0];
        let dt = 0.05f32;
        let mut t = 0.0f64;
        for _ in 0..20 {
            b.integrate(dt);
            t += dt as f64;
        }
        let y = 2.0 * t - 0.5 * 9.8 * t * t;
        assert!((b.pos[0] as f64 - t).abs() < 1e-5, "{:?}", b.pos);
        assert!((b.pos[1] as f64 - y).abs() < 1e-4, "{:?} {y}", b.pos);
        assert!((b.vel[1] as f64 - (2.0 - 9.8 * t)).abs() < 1e-4);
        assert!((b.acc[1] + 9.8).abs() < 1e-4, "{:?}", b.acc);
        assert_eq!(b.quat, [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_touched_body_steps_semi_implicitly_once() {
        let mut b = cube();
        b.gravity = [0.0, 0.0, -10.0];
        b.vel = [0.0, 0.0, 1.0];
        b.contact = true;
        b.integrate(0.125);
        // Velocity first, then position from the new velocity.
        assert_eq!(b.vel, [0.0, 0.0, -0.25]);
        assert_eq!(b.pos[2], -0.03125);
        assert_eq!(b.acc, [0.0, 0.0, -10.0]);
        assert!(!b.contact);
        // The flag is spent: the next step is RK4 again (exact here).
        b.integrate(0.125);
        assert_eq!(b.vel[2], -1.5);
        assert_eq!(b.pos[2], -0.03125 + (-0.25 - 0.625) * 0.125);
    }

    #[test]
    fn damping_decays_exponentially() {
        let mut b = cube();
        b.lin_damp = 0.5;
        b.vel = [4.0, 0.0, 0.0];
        b.rk4(0.1, false);
        // Each stage's acceleration is the exact mean decay from that stage's
        // velocity, so RK4 gives the series of exp(-c), c = 1 - exp(-dt/tau).
        let c = 1.0 - libm::exp(-0.2f64);
        let want = 4.0 * (1.0 - c + c * c / 2.0 - c * c * c / 6.0 + c * c * c * c / 24.0);
        assert!((b.vel[0] as f64 - want).abs() < 1e-5, "{} {want}", b.vel[0]);
    }

    #[test]
    fn speed_and_spin_are_clamped() {
        let mut b = cube();
        b.vel = [300.0, 400.0, 0.0];
        b.ang = [0.0, 100.0, 0.0];
        b.integrate(0.05);
        assert!((b.vel[0] - 150.0).abs() < 1e-3 && (b.vel[1] - 200.0).abs() < 1e-3, "{:?}", b.vel);
        // 0.25 / 0.05 * 2 pi = 31.4159 rad/s, kept by torque-free RK4 about a principal axis.
        assert!((b.ang[1] - 31.415_928).abs() < 1e-3, "{:?}", b.ang);
    }

    #[test]
    fn impulses_change_velocity_once() {
        let mut b = cube();
        b.imp_lin = [2.0, 0.0, 0.0];
        b.imp_ang = [0.0, 0.0, 4.0];
        b.rk4(0.05, false);
        assert_eq!(b.vel, [1.0, 0.0, 0.0]);
        assert_eq!(b.ang, [0.0, 0.0, 2.0]);
        assert_eq!(b.imp_lin, [0.0; 3]);
        b.rk4(0.05, false);
        assert_eq!(b.vel, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_still_body_rests_at_the_second_check() {
        let mut b = cube();
        let mut checks = 0;
        let mut first = None;
        for i in 0..40 {
            let before = b.rest_t;
            b.integrate(0.05);
            if b.rest_t < before {
                checks += 1;
                if b.stable && first.is_none() {
                    first = Some((i, checks));
                }
            }
        }
        // The first check compares with an all-zero saved matrix, so the body
        // rests at the second (13th and 25th steps: 0.6 s is passed, not met,
        // after 13 steps of 0.05 in f32).
        assert_eq!(first.map(|f| f.1), Some(2), "{first:?}");
        let mut m = cube();
        // The limits grow with the step: 0.05 * max(1, 50 dt) = 0.125 m per
        // check at 0.05 s steps, so 0.2 m/s (0.12 m) would still rest.
        m.vel = [0.25, 0.0, 0.0];
        for _ in 0..40 {
            m.integrate(0.05);
        }
        assert!(!m.stable);
    }

    #[test]
    fn body_frame_forces_turn_with_the_body() {
        let mut b = cube();
        let h = std::f32::consts::FRAC_1_SQRT_2;
        b.quat = [h, 0.0, 0.0, h];
        b.derive();
        b.local_force = true;
        b.force_local = [1.0, 0.0, 0.0];
        b.rk4(0.0, true);
        b.reload_forces();
        assert!((b.force[1] - 1.0).abs() < 1e-6 && b.force[0].abs() < 1e-6, "{:?}", b.force);
    }

    #[test]
    fn ground_contacts_take_points_under_the_land_plane() {
        // Flat land at z = 1 (the land's up is +z): one point under, one above.
        let pts = [[0.0, 0.0, 0.75], [1.0, 2.0, 1.5]];
        let c = ground_contacts(&pts, |_, _| 1.0, |_, _| [0.0, 0.0, 1.0]);
        assert_eq!(c, vec![GroundContact { point: [0.0, 0.0, 0.75], normal: [0.0, 0.0, 1.0], depth: 0.25 }]);
        // A sloped normal measures depth along it.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let c = ground_contacts(&[[0.0, 0.0, 0.0]], |_, _| 1.0, |_, _| [0.0, h, h]);
        assert!((c[0].depth - h).abs() < 1e-6, "{c:?}");
    }

    /// Bit patterns from the libm-based functions, the same on every system
    /// (std's sin/cos/exp/acos are the platform's and may differ).
    fn fixed_bits() -> Vec<u32> {
        let mut q = [1.0f32, 0.0, 0.0, 0.0];
        quat_step(&[0.3, -1.7, 2.9], &mut q, 0.05);
        quat_step(&[0.3, -1.7, 2.9], &mut q, 0.05);
        let mut b = cube();
        b.lin_damp = 0.7;
        b.ang_damp = 0.9;
        b.gravity = [0.0, -9.8, 0.0];
        b.vel = [1.25, 3.5, -0.75];
        b.ang = [0.4, 1.1, -2.3];
        for _ in 0..25 {
            b.integrate(0.05);
        }
        let mut v: Vec<u32> = q.iter().map(|x| x.to_bits()).collect();
        v.extend(b.pos.iter().chain(&b.quat).chain(&b.vel).chain(&b.ang).chain(&b.rest_m).map(|x| x.to_bits()));
        v.push(b.stable as u32);
        v
    }

    #[test]
    fn fixed_bit_patterns() {
        let got = fixed_bits();
        let want: &[u32] = &[
            0x3f7c5d25, 0x3c749868, 0xbdad4149, 0x3e13c6bf, 0x3f3ead5a, 0xc019b78c, 0xbee4d006,
            0x3f2266ef, 0x3e42bf5b, 0x3e4dda4b, 0xbf38c705, 0x3e646b76, 0xc0a05bfa, 0xbe090d49,
            0x3d5f0d50, 0x3dd2005b, 0xbf2a5288, 0xbdbad13d, 0xbf5832d4, 0xbf07169d, 0x3f7eeda6,
            0xbda4c93d, 0xbd31a3b5, 0xbbbf1f95, 0xbf07891c, 0x3f592c25, 0x3f3bb8a0, 0xc009e3c6,
            0xbee143f3, 0x00000000,
        ];
        assert_eq!(got, want, "{:#x?}", got);
    }
}
