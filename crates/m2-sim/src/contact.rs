//! Rigid-body contacts (scene.dll `xEntity::xPhysics::eContact` and its
//! solver), read through REA from the decompile of scene.dll and cited by
//! address. A contact is kept as the game's 0x1a4-byte record, a word per
//! offset, so the code below names fields by the offsets the listing uses:
//!
//! | offset | field |
//! |---|---|
//! | +0x0c / +0x10 / +0x14 | relative velocity along the normal / t1 / t2 |
//! | +0x18..+0x38 | the 3x3 impulse matrix K in (n, t1, t2) |
//! | +0x48 +0x4c +0x54 +0x58 +0x5c | its LDLᵀ factors |
//! | +0x60 / +0x84 | each body's inverse world inertia (copied) |
//! | +0xa8 / +0xb4 | each body's lever arm (point − centre of mass) |
//! | +0xc0 / +0xc4 | the bodies (`body` here) |
//! | +0xc8 / +0xcc | friction / restitution |
//! | +0xd0 / +0xdc / +0xe0 | point / depth / normal (from body 1 to body 0) |
//! | +0xec / +0xf8 | the tangents (0x1007c840) |
//! | +0x104 / +0x128 | each body's r×n, r×t1, r×t2 |
//! | +0x14c / +0x170 | each body's I⁻¹(r×n), I⁻¹(r×t1), I⁻¹(r×t2) |
//! | +0x194 / +0x198 | each body's share of K's normal entry |
//! | +0x19c | K built |
//!
//! Precision as in `rigid`: register values are f64, a store to the record,
//! a body or a stack float is an f32 round. Written from the decompile, whose
//! sums are not always in the listing's order [O]; not yet compared with a
//! recording bit for bit.
// The listing's sums are kept as written (`x = ... + x`).
#![allow(clippy::needless_range_loop, clippy::assign_op_pattern, clippy::neg_cmp_op_on_partial_ord)]

use crate::num::st;
use crate::rigid::Body;

fn f(x: f32) -> f64 {
    x as f64
}

/// One contact (0x1a4 bytes in the game).
#[derive(Debug, Clone, PartialEq)]
pub struct Contact {
    /// The record's words, by offset / 4.
    pub w: [f32; 0x69],
    /// +0xc0 / +0xc4: the bodies, as indices into the caller's slice.
    pub body: [Option<usize>; 2],
}

/// A material's physics values (`eMP_Physics`: +4 friction, +8 restitution).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Material {
    pub friction: f32,
    pub restitution: f32,
}

/// 0x10056860 / 0x100568d0: a contact's friction is the larger of the two
/// materials', its restitution the smaller.
pub fn combine(a: Material, b: Material) -> (f32, f32) {
    // !(b <= a) keeps the x87 compare's NaN case (then b's value).
    let friction = if b.friction > a.friction || b.friction.is_nan() || a.friction.is_nan() { b.friction } else { a.friction };
    let restitution = if a.restitution <= b.restitution { a.restitution } else { b.restitution };
    (friction, restitution)
}

/// 0x1007c840: two tangents for a unit normal.
fn tangents(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let n = n.map(f);
    if n[1].abs() < n[0].abs() {
        let k = 1.0 / (n[0] * n[0] + n[2] * n[2]).sqrt();
        let t0 = st(n[2] * k);
        let z = -(k * n[0]);
        let t2 = st(z);
        let a = [t0, 0.0, t2];
        let b = [st(z * n[1]), st(f(t0) * n[2] - f(t2) * n[0]), st(-(f(t0) * n[1]))];
        (a, b)
    } else {
        let k = 1.0 / (n[1] * n[1] + n[2] * n[2]).sqrt();
        let t1 = st(-(n[2] * k));
        let y = k * n[1];
        let t2 = st(y);
        let a = [0.0, t1, t2];
        let b = [st(y * n[1] - f(t1) * n[2]), st(-(f(t2) * n[0])), st(f(t1) * n[0])];
        (a, b)
    }
}

impl Contact {
    /// 0x10070a80 `eContact::eContact`: also marks both bodies touched
    /// (+0x1b0, the next `Integrate` takes the Euler step).
    pub fn new(bodies: &mut [Body], body: [Option<usize>; 2], point: [f32; 3], normal: [f32; 3], depth: f32, friction: f32, restitution: f32) -> Contact {
        for b in body.iter().flatten() {
            bodies[*b].contact = true;
        }
        let mut c = Contact { w: [0.0; 0x69], body };
        c.put3(0xd0, point);
        c.put3(0xe0, normal);
        c.w[0xdc / 4] = depth;
        c.w[0xc8 / 4] = friction;
        c.w[0xcc / 4] = restitution;
        c
    }

    fn g(&self, o: usize) -> f64 {
        f(self.w[o / 4])
    }
    fn s(&mut self, o: usize, v: f64) {
        self.w[o / 4] = st(v);
    }
    fn get3(&self, o: usize) -> [f64; 3] {
        [self.g(o), self.g(o + 4), self.g(o + 8)]
    }
    fn put3(&mut self, o: usize, v: [f32; 3]) {
        self.w[o / 4..o / 4 + 3].copy_from_slice(&v);
    }

    pub fn point(&self) -> [f32; 3] {
        [self.w[0xd0 / 4], self.w[0xd4 / 4], self.w[0xd8 / 4]]
    }
    pub fn normal(&self) -> [f32; 3] {
        [self.w[0xe0 / 4], self.w[0xe4 / 4], self.w[0xe8 / 4]]
    }
    pub fn depth(&self) -> f32 {
        self.w[0xdc / 4]
    }
    pub fn friction(&self) -> f32 {
        self.w[0xc8 / 4]
    }
    pub fn restitution(&self) -> f32 {
        self.w[0xcc / 4]
    }
    /// +0x0c: the normal relative velocity (negative: approaching).
    pub fn vn(&self) -> f32 {
        self.w[0xc / 4]
    }

    /// 0x100772f0: lever arms, inertia copies and relative velocities;
    /// `mode` 2 adds the depth over `relax` to the normal one.
    pub fn setup(&mut self, bodies: &[Body], dt: f32, mode: i32, relax: f32) {
        let frictionless = self.g(200) == 0.0;
        if !frictionless {
            let (a, b) = tangents(self.normal());
            self.put3(0xec, a);
            self.put3(0xf8, b);
            self.s(0x10, 0.0);
            self.s(0x14, 0.0);
        }
        self.s(0xc, 0.0);
        for i in 0..2 {
            let Some(bi) = self.body[i] else { continue };
            let bd = &bodies[bi];
            // 0x10079e90: the inverse world inertia, row by row.
            for r in 0..3 {
                self.put3(0x60 + i * 0x24 + r * 0xc, bd.iw_inv[r]);
            }
            // Virtual +0x18 (0x1007a0f0) is the position (+0x20).
            let ro = 0xa8 + i * 0xc;
            let p = self.point();
            let r = [st(f(p[0]) - f(bd.pos[0])), st(f(p[1]) - f(bd.pos[1])), st(f(p[2]) - f(bd.pos[2]))];
            self.put3(ro, r);
            let r = r.map(f);
            let w = bd.ang.map(f);
            let v = bd.vel.map(f);
            let n = self.get3(0xe0);
            // w × r is stored (0x100773b5.., 0x100775c5..); v + it stays
            // on the stack; the sums run as the listing adds them.
            let c = [st(r[2] * w[1] - r[1] * w[2]), st(w[2] * r[0] - r[2] * w[0]), st(r[1] * w[0] - w[1] * r[0])];
            let u = [v[0] + f(c[0]), v[1] + f(c[1]), v[2] + f(c[2])];
            if frictionless {
                let un = u[1] * n[1] + u[2] * n[2] + u[0] * n[0];
                let vn = if i == 0 { un + self.g(0xc) } else { self.g(0xc) - un };
                self.s(0xc, vn);
            } else {
                let g = if 0.0 < dt {
                    let h = f(dt) * 0.5;
                    [f(bd.gravity[0]) * h, f(bd.gravity[1]) * h, f(bd.gravity[2]) * h]
                } else {
                    [0.0; 3]
                };
                let t1 = self.get3(0xec);
                let t2 = self.get3(0xf8);
                let un = n[2] * u[2] + n[1] * u[1] + n[0] * u[0];
                let u1 = t1[2] * g[2] + t1[1] * g[1] + t1[2] * u[2] + t1[1] * u[1] + t1[0] * g[0] + t1[0] * u[0];
                let a = t2[2] * g[2] + t2[1] * g[1] + t2[2] * u[2] + t2[1] * u[1];
                if i == 0 {
                    let u2 = a + t2[0] * u[0] + t2[0] * g[0];
                    self.s(0xc, un + self.g(0xc));
                    self.s(0x10, u1 + self.g(0x10));
                    self.s(0x14, u2 + self.g(0x14));
                } else {
                    let u2 = a + t2[0] * g[0] + t2[0] * u[0];
                    self.s(0xc, self.g(0xc) - un);
                    self.s(0x10, self.g(0x10) - u1);
                    self.s(0x14, self.g(0x14) - u2);
                }
            }
        }
        if mode == 2 {
            self.s(0xc, self.g(0xc) - self.g(0xdc) / f(relax));
        }
    }

    /// 0x10077660: the impulse matrix K (and its LDLᵀ factors with friction).
    fn build_k(&mut self, bodies: &[Body]) {
        let ms: [f64; 2] = [0, 1].map(|i| self.body[i].map_or(0.0, |b| f(bodies[b].mass)));
        let m = |i: usize| ms[i];
        if self.g(200) == 0.0 {
            self.s(0x18, 0.0);
            for i in 0..2 {
                if self.body[i].is_none() {
                    continue;
                }
                let r = self.get3(0xa8 + i * 0xc);
                let n = self.get3(0xe0);
                let o = 0x104 + i * 0x24;
                self.s(o, r[1] * n[2] - r[2] * n[1]);
                self.s(o + 4, r[2] * n[0] - r[0] * n[2]);
                self.s(o + 8, n[1] * r[0] - n[0] * r[1]);
                let a = self.get3(o);
                let mi = 0x60 + i * 0x24;
                let q = |k: usize| self.g(mi + k * 4);
                // 0x1007809d..: I⁻¹ a row by row, then a · it.
                let r0 = q(0) * a[0] + q(2) * a[2] + q(1) * a[1];
                let r1 = q(5) * a[2] + q(4) * a[1] + q(3) * a[0];
                let r2 = q(8) * a[2] + q(7) * a[1] + q(6) * a[0];
                let v = r0 * a[0] + r1 * a[1] + r2 * a[2];
                self.s(0x194 + i * 4, v);
                self.s(0x18, v + self.g(0x18));
                self.s(0x18, 1.0 / m(i) + self.g(0x18));
            }
            return;
        }
        let (b0, b1) = (self.body[0].is_some(), self.body[1].is_some());
        let (k00, k11, k22);
        if b0 == b1 {
            for o in (0x18..=0x38).step_by(4) {
                self.s(o, 0.0);
            }
            let w = self.w;
            let g = |o: usize| f(w[o / 4]);
            let mut v1 = g(0xa8) * g(0x74);
            let mut v4 = g(0x64) * g(0xac) - g(0x70) * g(0xa8);
            let mut v6 = g(0xa8) * g(0x80) - g(0x68) * g(0xb0);
            let mut v2 = g(0x68) * g(0xac) - v1;
            let mut v5 = g(0x60) * g(0xac) - g(0x64) * g(0xa8);
            let mut v3 = g(0xac) * g(0x74);
            let mut v12 = g(0xac) * g(0xac) * g(0x80) + (g(0x70) * g(0xb0) - (v3 + v3)) * g(0xb0);
            let mut v7 = g(0xa8) * v6 + (g(0x60) * g(0xb0) - g(0x68) * g(0xa8)) * g(0xb0);
            let mut v9 = v5 * g(0xac) - g(0xa8) * v4;
            v1 = (v1 - g(0x64) * g(0xb0)) * g(0xb0) - v6 * g(0xac);
            let mut v10 = v4 * g(0xb0) - v2 * g(0xac);
            let mut v8 = g(0xa8) * v2 - v5 * g(0xb0);
            let k0 = g(0xe0) * (g(0xe0) * v12 + g(0xe4) * v1 + g(0xe8) * v10) + (g(0xe4) * v7 + g(0xe0) * v1 + g(0xe8) * v8) * g(0xe4) + g(0xe8) * (g(0xe0) * v10 + g(0xe4) * v8 + g(0xe8) * v9);
            self.s(0x194, k0);
            v4 = g(0xb4) * g(0x98);
            v6 = g(0x88) * g(0xb8) - g(0x94) * g(0xb4);
            v2 = g(0xb4) * g(0xa4) - g(0x8c) * g(0xbc);
            v5 = g(0x8c) * g(0xb8) - v4;
            let mut v11 = g(0x84) * g(0xb8) - g(0x88) * g(0xb4);
            v3 = g(0xb8) * g(0x98);
            v12 = g(0xb8) * g(0xb8) * g(0xa4) + (g(0x94) * g(0xbc) - (v3 + v3)) * g(0xbc) + v12;
            v7 = (g(0x84) * g(0xbc) - g(0x8c) * g(0xb4)) * g(0xbc) + g(0xb4) * v2 + v7;
            v9 = (v11 * g(0xb8) - g(0xb4) * v6) + v9;
            v1 = ((v4 - g(0x88) * g(0xbc)) * g(0xbc) - v2 * g(0xb8)) + v1;
            v10 = (v6 * g(0xbc) - v5 * g(0xb8)) + v10;
            v8 = (g(0xb4) * v5 - v11 * g(0xbc)) + v8;
            v11 = v12 * g(0xe0) + g(0xe4) * v1 + g(0xe8) * v10;
            v2 = g(0xec) * v12 + g(0xf0) * v1 + g(0xf4) * v10;
            v5 = v1 * g(0xe0) + g(0xe4) * v7 + g(0xe8) * v8;
            v6 = g(0xec) * v1 + g(0xf0) * v7 + g(0xf4) * v8;
            v4 = v10 * g(0xe0) + g(0xe8) * v9 + g(0xe4) * v8;
            v3 = g(0xec) * v10 + g(0xf4) * v9 + g(0xf0) * v8;
            let d0 = v11 * g(0xe0) + g(0xe8) * v4 + g(0xe4) * v5;
            let d1 = g(0xec) * v2 + g(0xf4) * v3 + g(0xf0) * v6;
            let d2 = g(0xf8) * (g(0x100) * v10 + g(0xfc) * v1 + g(0xf8) * v12) + g(0xfc) * (g(0x100) * v8 + g(0xfc) * v7 + g(0xf8) * v1) + g(0x100) * (v10 * g(0xf8) + g(0xfc) * v8 + g(0x100) * v9);
            let o01 = g(0xec) * v11 + g(0xf4) * v4 + g(0xf0) * v5;
            let o02 = v11 * g(0xf8) + g(0xfc) * v5 + g(0x100) * v4;
            let o12 = g(0x100) * v3 + g(0xfc) * v6 + g(0xf8) * v2;
            self.s(0x18, d0);
            self.s(0x28, d1);
            self.s(0x38, d2);
            self.s(0x1c, o01);
            self.s(0x24, o01);
            self.s(0x20, o02);
            self.s(0x30, o02);
            self.s(0x2c, o12);
            self.s(0x34, o12);
            self.s(0x198, self.g(0x18) - self.g(0x194));
            let inv = 1.0 / m(0) + f(st(1.0 / m(1)));
            k00 = self.g(0x18) + inv;
            self.s(0x18, k00);
            k11 = self.g(0x28) + inv;
            self.s(0x28, k11);
            k22 = self.g(0x38) + inv;
            self.s(0x38, k22);
        } else {
            let i = usize::from(b1);
            let r = self.get3(0xa8 + i * 0xc);
            let base = i * 0x24;
            for (k, a) in [0xe0, 0xec, 0xf8].into_iter().enumerate() {
                let n = self.get3(a);
                let o = 0x104 + base + k * 0xc;
                self.s(o, n[2] * r[1] - r[2] * n[1]);
                self.s(o + 4, r[2] * n[0] - n[2] * r[0]);
                self.s(o + 8, n[1] * r[0] - n[0] * r[1]);
            }
            // Row k of the inverse inertia against each r×a: column a of
            // I⁻¹(r×·) at +0x14c + a*0xc.
            for row in 0..3 {
                let q = self.get3(0x60 + base + row * 0xc);
                for a in 0..3 {
                    let x = self.get3(0x104 + base + a * 0xc);
                    self.s(0x14c + base + a * 0xc + row * 4, q[0] * x[0] + x[1] * q[1] + x[2] * q[2]);
                }
            }
            // The off-diagonal entries, (r×a)·I⁻¹(r×b) for a < b.
            for a in 0..3 {
                let x = self.get3(0x104 + base + a * 0xc);
                for b in a + 1..3 {
                    let m = self.get3(0x14c + base + b * 0xc);
                    let v = x[1] * m[1] + m[2] * x[2] + m[0] * x[0];
                    self.s(0x18 + a * 0xc + b * 4, v);
                    self.s(0x18 + b * 0xc + a * 4, v);
                }
            }
            let w = self.w;
            let g = |o: usize| f(w[(o + base) / 4]);
            let d0 = g(0x104) * g(0x14c) + g(0x108) * g(0x150) + g(0x10c) * g(0x154);
            let d1 = g(0x158) * g(0x110) + g(0x114) * g(0x15c) + g(0x118) * g(0x160);
            let d2 = g(0x11c) * g(0x164) + g(0x120) * g(0x168) + g(0x124) * g(0x16c);
            self.s(0x18, d0);
            self.s(0x28, d1);
            self.s(0x38, d2);
            self.w[(0x194 + i * 4) / 4] = self.w[0x18 / 4];
            let inv = 1.0 / m(i);
            k00 = self.g(0x18) + inv;
            self.s(0x18, k00);
            k11 = self.g(0x28) + inv;
            self.s(0x28, k11);
            k22 = self.g(0x38) + inv;
            self.s(0x38, k22);
        }
        // LDLᵀ of K, from the register sums (not the stored entries).
        let l20 = self.g(0x30) * (1.0 / k00);
        self.s(0x54, l20);
        let e = self.g(0x34) - l20 * self.g(0x24);
        let l10 = (1.0 / k00) * self.g(0x24);
        self.s(0x48, l10);
        let d1 = k11 - l10 * self.g(0x24);
        self.s(0x4c, d1);
        let l21 = e / d1;
        self.s(0x5c, (k22 - self.g(0x30) * l20) - e * l21);
        self.s(0x58, l21);
    }

    /// 0x100782b0: the impulse that changes the normal velocity by
    /// `target` (with friction, inside the cone), applied to the bodies;
    /// returns each body's velocity and spin change (body 0, then 1).
    pub fn apply(&mut self, bodies: &mut [Body], target: f32) -> ([f32; 6], [f32; 6]) {
        if self.w[0x19c / 4] == 0.0 {
            self.build_k(bodies);
            self.w[0x19c / 4] = f32::from_bits(1);
            self.w[0x1a0 / 4] = f32::from_bits(1);
        }
        let mut dv = [0.0f32; 6];
        let mut dw = [0.0f32; 6];
        let p3 = f(target);
        let push = |bodies: &mut [Body], b: usize, dv: &[f32], dw: &[f32]| {
            let bd = &mut bodies[b];
            for k in 0..3 {
                bd.vel[k] = st(f(dv[k]) + f(bd.vel[k]));
            }
            bd.dirty = true;
            for k in 0..3 {
                bd.ang[k] = st(f(dw[k]) + f(bd.ang[k]));
            }
        };
        if self.g(200) == 0.0 {
            // FSTP [esp+0x30]: the impulse is a stored float.
            let j = f(st(p3 / self.g(0x18)));
            let n = self.get3(0xe0);
            for i in 0..2 {
                let Some(b) = self.body[i] else { continue };
                let m = f(bodies[b].mass);
                let (s, inv) = if i == 0 { (j, j / m) } else { (-j, -(j / m)) };
                let a = self.get3(0x104 + i * 0x24).map(|x| x * s);
                let q = |k: usize| self.g(0x60 + i * 0x24 + k * 4);
                dv[i * 3] = st(n[0] * inv);
                dv[i * 3 + 1] = st(n[1] * inv);
                dv[i * 3 + 2] = st(n[2] * inv);
                // Sums as the listing adds them (0x10078357..): last column first.
                dw[i * 3] = st(q(2) * a[2] + q(1) * a[1] + q(0) * a[0]);
                dw[i * 3 + 1] = st(q(5) * a[2] + q(4) * a[1] + q(3) * a[0]);
                dw[i * 3 + 2] = st(q(8) * a[2] + q(7) * a[1] + q(6) * a[0]);
                push(bodies, b, &dv[i * 3..i * 3 + 3], &dw[i * 3..i * 3 + 3]);
            }
            return (dv, dw);
        }
        let mu = self.g(200);
        let a1 = -self.g(0x10) - p3 * self.g(0x48);
        let inv_k = 1.0 / self.g(0x18);
        let mut jt2 = (-self.g(0x14) - (self.g(0x54) * p3 + self.g(0x58) * a1)) / self.g(0x5c);
        let mut jt1 = a1 / self.g(0x4c) - self.g(0x58) * jt2;
        let mut jn = inv_k * p3 - (jt1 * self.g(0x48) + self.g(0x54) * jt2);
        let len = (jt1 * jt1 + jt2 * jt2).sqrt();
        if mu * jn < len {
            let il = 1.0 / len;
            jn = p3 / ((self.g(0x1c) * jt1 + self.g(0x20) * jt2) * mu * il + self.g(0x18));
            if 0.0 <= jn {
                let s = mu * il * jn;
                jt1 *= s;
                jt2 *= s;
            } else {
                jn = -((self.g(0xcc) + 1.0) * self.g(0xc) * inv_k);
                jt1 = 0.0;
                jt2 = 0.0;
            }
        }
        let n = self.get3(0xe0);
        let t1 = self.get3(0xec);
        let t2 = self.get3(0xf8);
        let p = [
            // 0x10078605..: (t1·jt1 + t2·jt2) + n·jn.
            st(t1[0] * jt1 + t2[0] * jt2 + n[0] * jn),
            st(t1[1] * jt1 + t2[1] * jt2 + n[1] * jn),
            st(t1[2] * jt1 + t2[2] * jt2 + n[2] * jn),
        ];
        let pp = p.map(f);
        if let (Some(b0), Some(b1)) = (self.body[0], self.body[1]) {
            let k = 1.0 / f(bodies[b0].mass);
            dv[0] = st(k * pp[0]);
            dv[1] = st(pp[1] * k);
            dv[2] = st(pp[2] * k);
            let r = self.get3(0xa8);
            let a = pp[2] * r[1] - pp[1] * r[2];
            let b = pp[0] * r[2] - r[0] * pp[2];
            let c = r[0] * pp[1] - pp[0] * r[1];
            let q = |o: usize| self.g(o);
            dw[0] = st(q(0x68) * c + q(0x64) * b + q(0x60) * a);
            dw[1] = st(q(0x74) * c + q(0x70) * b + q(0x6c) * a);
            dw[2] = st(q(0x7c) * b + q(0x80) * c + q(0x78) * a);
            push(bodies, b0, &dv[0..3], &dw[0..3]);
            let k = -1.0 / f(bodies[b1].mass);
            dv[3] = st(k * pp[0]);
            dv[4] = st(pp[1] * k);
            dv[5] = st(pp[2] * k);
            let r = self.get3(0xb4);
            let a = pp[1] * r[2] - pp[2] * r[1];
            let b = r[0] * pp[2] - pp[0] * r[2];
            let c = pp[0] * r[1] - r[0] * pp[1];
            dw[3] = st(q(0x8c) * c + q(0x88) * b + q(0x84) * a);
            dw[4] = st(q(0x98) * c + q(0x94) * b + q(0x90) * a);
            dw[5] = st(q(0xa0) * b + q(0xa4) * c + q(0x9c) * a);
            push(bodies, b1, &dv[3..6], &dw[3..6]);
            return (dv, dw);
        }
        let i = usize::from(self.body[1].is_some());
        let Some(b) = self.body[i] else { return (dv, dw) };
        let m = |k: usize| self.g(0x14c + i * 0x24 + k * 4);
        dw[i * 3] = st(m(6) * jt2 + m(3) * jt1 + m(0) * jn);
        dw[i * 3 + 1] = st(m(7) * jt2 + m(4) * jt1 + m(1) * jn);
        dw[i * 3 + 2] = st(jt2 * m(8) + m(5) * jt1 + m(2) * jn);
        let k = 1.0 / f(bodies[b].mass);
        dv[i * 3] = st(pp[0] * k);
        dv[i * 3 + 1] = st(pp[1] * k);
        dv[i * 3 + 2] = st(k * pp[2]);
        push(bodies, b, &dv[i * 3..i * 3 + 3], &dw[i * 3..i * 3 + 3]);
        (dv, dw)
    }

    /// The velocity change an applied impulse made at this contact's side
    /// `s` (lever arm r): dv + dw × r as the solver's update loop
    /// (0x1007918b.., 0x100792b3..) keeps it: x is stored, y and z stay on
    /// the stack for the normal; the tangents read all three stored. dw × r's
    /// y is stored before adding dv, but its x when this contact's second
    /// body is the applied contact's first (0x100792b3).
    /// Returns (for the normal, stored).
    fn point_change(&self, s: usize, x_first: bool, dv: &[f32], dw: &[f32]) -> ([f64; 3], [f64; 3]) {
        let r = self.get3(0xa8 + s * 0xc);
        let v = [f(dv[0]), f(dv[1]), f(dv[2])];
        let w = [f(dw[0]), f(dw[1]), f(dw[2])];
        let cx = w[1] * r[2] - w[2] * r[1];
        let cy = w[2] * r[0] - w[0] * r[2];
        let cz = w[0] * r[1] - w[1] * r[0];
        let (ux, uy) = if !x_first { (f(st(cx + v[0])), v[1] + f(st(cy))) } else { (f(st(v[0] + f(st(cx)))), cy + v[1]) };
        let uz = cz + v[2];
        ([ux, uy, uz], [ux, f(st(uy)), f(st(uz))])
    }
}

/// `SimulateBody` 0x10075eb0 -> `eSimulatorRigidBody::OnContact`
/// 0x100758f0: a body's ground contact (`rigid::ground_contacts`) as the
/// contact it adds, with the land's and the volume's materials combined.
pub fn ground(bodies: &mut [Body], body: usize, g: &crate::rigid::GroundContact, land: Material, volume: Material) -> Contact {
    let (mu, e) = combine(land, volume);
    Contact::new(bodies, [Some(body), None], g.point, g.normal, g.depth, mu, e)
}

/// 0x10078fd0 with the contact quant's arguments (mode 2: velocities only;
/// its position pass 0x10078a60 never runs): set every contact up, then up
/// to 4n times push the contact whose (1 + e)·vn is lowest below `-slop`
/// and update the others' relative velocities.
pub fn solve(cs: &mut [Contact], bodies: &mut [Body], relax: f32, dt: f32, slop: f32) {
    let n = cs.len();
    for c in cs.iter_mut() {
        c.setup(bodies, dt, 2, relax);
        c.w[0x19c / 4] = 0.0;
        c.w[0x1a0 / 4] = 0.0;
    }
    for _ in 0..n * 4 {
        let mut best = -f(slop);
        let mut pick = None;
        for (i, c) in cs.iter().enumerate() {
            let v = (c.g(0xcc) + 1.0) * c.g(0xc);
            if v < best {
                best = v;
                pick = Some(i);
            }
        }
        let Some(k) = pick else { break };
        let (dv, dw) = cs[k].apply(bodies, st(f(slop) - best));
        let applied = cs[k].body;
        for c in cs.iter_mut() {
            for s in 0..2 {
                let Some(b) = c.body[s] else { continue };
                let side = if Some(b) == applied[0] {
                    0
                } else if Some(b) == applied[1] {
                    1
                } else {
                    continue;
                };
                let (u, ur) = c.point_change(s, s == 1 && side == 0, &dv[side * 3..side * 3 + 3], &dw[side * 3..side * 3 + 3]);
                let n = c.get3(0xe0);
                let un = u[2] * n[2] + u[1] * n[1] + n[0] * u[0];
                let fr = c.g(200) != 0.0;
                let (t1, t2) = (c.get3(0xec), c.get3(0xf8));
                let u1 = t1[2] * ur[2] + t1[1] * ur[1] + t1[0] * ur[0];
                let u2 = t2[2] * ur[2] + t2[1] * ur[1] + t2[0] * ur[0];
                if s == 0 {
                    c.s(0xc, un + c.g(0xc));
                    if fr {
                        c.s(0x10, u1 + c.g(0x10));
                        c.s(0x14, u2 + c.g(0x14));
                    }
                } else {
                    c.s(0xc, c.g(0xc) - un);
                    if fr {
                        c.s(0x10, c.g(0x10) - u1);
                        c.s(0x14, c.g(0x14) - u2);
                    }
                }
            }
        }
    }
}

/// 0x10071210: the quant's relaxation time for `dt` (0.04 s at 0.01 s
/// steps or less, 0.12 s above 0.1 s, linear between).
pub fn relax(dt: f32) -> f32 {
    if !(0.01 < dt) {
        0.04
    } else if dt < 0.1 {
        st((f(dt) - f(0.01f32)) * f(0.888_888_84f32) + f(0.04f32))
    } else {
        0.12
    }
}

/// 0x10071210, the contacts extender's quant: split the quant's contacts
/// into islands (bodies shared, found by scanning the rest from the back
/// and swapping the found one out) and solve each.
pub fn quant(mut list: Vec<Contact>, bodies: &mut [Body], dt: f32) {
    let rx = relax(dt);
    while !list.is_empty() {
        let mut island = vec![list.swap_remove(0)];
        let mut i = 0;
        while i < island.len() {
            let [a, b] = island[i].body;
            let mut j = list.len();
            while j > 0 {
                j -= 1;
                let c = &list[j];
                let hit = |x: Option<usize>| x.is_some() && (c.body[0] == x || c.body[1] == x);
                if hit(a) || hit(b) {
                    island.push(list.swap_remove(j));
                }
            }
            i += 1;
        }
        solve(&mut island, bodies, rx, dt, 0.0025);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Body {
        let mut b = Body { mass: 2.0, inertia: [1.0; 3], quat: [1.0, 0.0, 0.0, 0.0], ..Default::default() };
        b.derive();
        b
    }

    #[test]
    fn materials_combine_as_the_game() {
        let a = Material { friction: 0.3, restitution: 0.2 };
        let b = Material { friction: 0.6, restitution: 0.1 };
        assert_eq!(combine(a, b), (0.6, 0.1));
        assert_eq!(combine(b, a), (0.6, 0.1));
    }

    #[test]
    fn relax_follows_the_step() {
        assert_eq!(relax(0.005), 0.04);
        assert_eq!(relax(0.2), 0.12);
        assert!((relax(0.064) - 0.088).abs() < 1e-6);
    }

    #[test]
    fn tangents_are_orthonormal() {
        for n in [[0.0, 0.0, 1.0], [0.6, 0.0, 0.8], [0.0, 0.6, 0.8], [0.8, 0.6, 0.0]] {
            let (a, b) = tangents(n);
            let d = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
            assert!(d(a, n).abs() < 1e-6 && d(b, n).abs() < 1e-6 && d(a, b).abs() < 1e-6);
            assert!((d(a, a) - 1.0).abs() < 1e-6 && (d(b, b) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_falling_box_stops_on_the_ground() {
        // Frictionless, no bounce: the contact under the centre takes the
        // whole approach speed (plus the slop) out in one push.
        let mut bodies = vec![cube()];
        bodies[0].vel = [0.0, 0.0, -3.0];
        let c = Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 0.0, 0.0);
        assert!(bodies[0].contact);
        quant(vec![c], &mut bodies, 0.05);
        assert!((bodies[0].vel[2] - 0.0025).abs() < 1e-6, "{:?}", bodies[0].vel);
        assert_eq!(bodies[0].ang, [0.0; 3]);
        assert!(bodies[0].dirty);
    }

    #[test]
    fn restitution_bounces_and_depth_pushes_out() {
        let mut bodies = vec![cube()];
        bodies[0].vel = [0.0, 0.0, -2.0];
        let c = Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 0.0, 0.5);
        quant(vec![c], &mut bodies, 0.05);
        assert!((bodies[0].vel[2] - 1.0025).abs() < 1e-5, "{:?}", bodies[0].vel);
        let mut bodies = vec![cube()];
        let c = Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.01, 0.0, 0.0);
        quant(vec![c], &mut bodies, 0.05);
        // depth / relax (0.076 s at 0.05 s steps) plus the slop.
        assert!((bodies[0].vel[2] - (0.01 / relax(0.05) + 0.0025)).abs() < 1e-5, "{:?}", bodies[0].vel);
    }

    #[test]
    fn friction_stops_sliding_inside_the_cone() {
        // A box sliding at 0.5 m/s while landing at 3 m/s with friction 1:
        // the cone allows the whole tangential stop.
        let mut bodies = vec![cube()];
        bodies[0].vel = [0.5, 0.0, -3.0];
        let c = Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 1.0, 0.0);
        quant(vec![c], &mut bodies, 0.0);
        let v = bodies[0].vel;
        assert!(v[2] > 0.0 && v[0].abs() < 0.5, "{v:?}");
        // Low friction only slows it.
        let mut bodies = vec![cube()];
        bodies[0].vel = [5.0, 0.0, -1.0];
        let c = Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 0.1, 0.0);
        quant(vec![c], &mut bodies, 0.0);
        let v = bodies[0].vel;
        assert!(v[0] > 4.0 && v[0] < 5.0, "{v:?}");
    }

    #[test]
    fn islands_split_by_shared_bodies() {
        // Two bodies, each on its own contacts: solved separately, each
        // stops.
        let mut bodies = vec![cube(), cube()];
        bodies[0].vel = [0.0, 0.0, -1.0];
        bodies[1].vel = [0.0, 0.0, -2.0];
        bodies[1].pos = [10.0, 0.0, 0.0];
        let cs = vec![
            Contact::new(&mut bodies, [Some(0), None], [0.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 0.0, 0.0),
            Contact::new(&mut bodies, [Some(1), None], [10.0, 0.0, -0.5], [0.0, 0.0, 1.0], 0.0, 0.0, 0.0),
        ];
        quant(cs, &mut bodies, 0.05);
        assert!((bodies[0].vel[2] - 0.0025).abs() < 1e-6 && (bodies[1].vel[2] - 0.0025).abs() < 1e-6);
    }
}
