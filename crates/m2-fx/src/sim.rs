//! pf.dll particle simulation and paint.
//!
//! * Emitter update FUN_1000eac0, birth count FUN_100101b0, spawn
//!   FUN_1000f070 -> FUN_1000bac0, particle tick FUN_1000f7a0, paint
//!   FUN_10004370 and the sprite batch callback 0x1000d290.
//! * Each particle owns three seeds (+0x18 quant, +0x1c render, +0x20
//!   shared). Every evaluation reseeds the streams from them (tick: quant and
//!   shared, FUN_100073d0; paint: render and shared), so a random operator
//!   parameter is a per-particle constant.

use std::f32::consts::{PI, TAU};

use crate::flow::{self, Anim, Animate, Cmp, Collide, FlowDef, Op, PAINT, SIM};
use crate::math::{add, cross, dot, len, lerp, mul, normalize, sub, Mat, V3};
use crate::rng::Lcg;
use crate::sprite::wrap;
use crate::FxWorld;

pub(crate) const PENDING: u8 = 1;
pub(crate) const RESET: u8 = 2;
pub(crate) const DELETE: u8 = 4;
const LAND_INIT: u8 = 1;
const LAND_COLLIDED: u8 = 2;

/// The pool size (g_PFMaxParticles); here per instance.
pub(crate) const POOL: usize = 40_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Particle {
    pub pos: V3,
    pub vel: V3,
    /// quant, render, shared.
    pub seeds: [u32; 3],
    pub born: u32,
    pub stage_ms: u32,
    pub stage: u8,
    pub tags: u8,
    pub flags: u8,
    pub land: u8,
    pub shape: Option<u16>,
    /// WorldBoundOpacity at spawn; always 255 here.
    pub opacity: u8,
    pub local_init: bool,
    pub dead: bool,
}

impl Particle {
    fn new(pos: V3, now: u32, g: &mut Lcg) -> Particle {
        // Seeds are drawn +0x20, +0x1c, +0x18.
        let s = g.next_u32();
        let r = g.next_u32();
        let q = g.next_u32();
        Particle {
            pos,
            vel: [0.0; 3],
            seeds: [q, r, s],
            born: now,
            stage_ms: now,
            stage: 0,
            tags: 0,
            flags: 0,
            land: 0,
            shape: None,
            opacity: 255,
            local_init: false,
            dead: false,
        }
    }
}

/// The emitter frame of one flow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Emitter {
    pub cur: Mat,
    pub prev_inv: Mat,
    pub last_t: V3,
    pub vel: V3,
    first: bool,
}

impl Emitter {
    pub fn new() -> Emitter {
        Emitter { cur: Mat::IDENTITY, prev_inv: Mat::IDENTITY, last_t: [0.0; 3], vel: [0.0; 3], first: true }
    }

    pub fn t(&self) -> V3 {
        self.cur.t
    }

    pub fn z(&self) -> V3 {
        self.cur.r[2]
    }

    pub fn rot(&self, v: V3) -> V3 {
        self.cur.vector(v)
    }

    /// T = bone position + offset (world, unrotated); R = identity with
    /// `axis_z`, else the bone rows with rows 0 and 2 swapped.
    pub fn update(&mut self, bone: &Mat, f: &FlowDef, dt: f32) {
        let t = add(bone.t, f.offset);
        let r = if f.axis_z { Mat::IDENTITY.r } else { [bone.r[2], bone.r[1], bone.r[0]] };
        let next = Mat { r, t };
        if self.first {
            self.first = false;
            self.cur = next;
            self.prev_inv = next.inverse();
            self.last_t = t;
            self.vel = [0.0; 3];
            return;
        }
        self.prev_inv = self.cur.inverse();
        self.last_t = self.cur.t;
        self.cur = next;
        self.vel = if dt > 0.0 { mul(sub(t, self.last_t), 1.0 / dt) } else { [0.0; 3] };
    }
}

/// eBirth state.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BirthState {
    pub started: bool,
    pub start: u32,
    pub acc: f32,
    pub alive: i32,
    pub dead: bool,
}

impl BirthState {
    /// Particles to spawn this tick; None once `time_to_live` has run out.
    pub fn count(&mut self, b: &flow::Birth, now: u32, dt: f32, pool_free: i32) -> Option<i32> {
        if self.dead {
            return None;
        }
        if !self.started {
            self.started = true;
            self.start = now;
            self.acc = b.batch as f32;
        } else if b.time_to_live > 0.0 && now.wrapping_sub(self.start) as f32 / 1000.0 >= b.time_to_live {
            self.dead = true;
            return None;
        }
        self.acc = if b.speed == 0.0 { b.limit as f32 } else { self.acc + dt * b.speed };
        let mut cap = pool_free;
        if b.limit > 0 {
            cap = cap.min(b.limit - self.alive);
        }
        let n = cap.min(self.acc as i32);
        if n < b.batch || n <= 0 {
            return Some(0);
        }
        if b.batch == 0 {
            self.alive += n;
            self.acc -= n as f32;
            Some(n)
        } else {
            self.alive += b.batch;
            self.acc = 0.0;
            Some(b.batch)
        }
    }
}

/// Paint channels of one evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Paint {
    pub v: [f32; 23],
    pub present: u32,
}

impl Default for Paint {
    fn default() -> Self {
        Paint { v: [0.0; 23], present: 0 }
    }
}

impl Paint {
    pub fn has(&self, c: usize) -> bool {
        self.present & (1 << c) != 0
    }

    pub fn get(&self, c: usize) -> f32 {
        if self.has(c) {
            self.v[c]
        } else {
            flow::ch_default(c)
        }
    }

    pub fn set(&mut self, c: usize, v: f32) {
        self.v[c] = v;
        self.present |= 1 << c;
    }

    /// FUN_10011a10 colour build: white, then each present channel as a
    /// truncated byte that wraps. RGBA.
    pub fn color(&self) -> [u8; 4] {
        let b = |c: usize| if self.has(c) { wrap(self.v[c]) } else { 255 };
        [b(1), b(2), b(3), b(flow::ALPHA)]
    }

    /// FUN_10011ba0: prescale, prerotate x/y/z, preshift, scale, rotate,
    /// shift, each multiplied on the right. None when no transform channel
    /// is present.
    pub fn matrix(&self) -> Option<Mat> {
        if self.present & 0x3F_FFF0 == 0 {
            return None;
        }
        let mut m = Mat::IDENTITY;
        let any = |a: usize| (a..a + 3).any(|c| self.has(c));
        let v3 = |a: usize| [self.get(a), self.get(a + 1), self.get(a + 2)];
        if any(4) {
            m = m.then(&Mat::scale(v3(4)));
        }
        rotate(&mut m, self, 16);
        if any(10) {
            m = m.then(&Mat::translate(v3(10)));
        }
        if any(7) {
            m = m.then(&Mat::scale(v3(7)));
        }
        rotate(&mut m, self, 19);
        if any(13) {
            m = m.then(&Mat::translate(v3(13)));
        }
        Some(m)
    }
}

fn rotate(m: &mut Mat, p: &Paint, a: usize) {
    if p.has(a) {
        *m = m.then(&Mat::rot_x(p.v[a]));
    }
    if p.has(a + 1) {
        *m = m.then(&Mat::rot_y(p.v[a + 1]));
    }
    if p.has(a + 2) {
        *m = m.then(&Mat::rot_z(p.v[a + 2]));
    }
}

/// A world with flat ground, for the paint pass and tests.
pub(crate) struct NoWorld;

impl FxWorld for NoWorld {
    fn ground(&self, _: f32, _: f32) -> f32 {
        f32::NEG_INFINITY
    }
    fn water_altitude(&self) -> f32 {
        f32::NEG_INFINITY
    }
    fn wind(&self) -> [f32; 3] {
        [0.0; 3]
    }
}

/// Evaluation context of one particle in one pass.
pub(crate) struct Cx<'a> {
    pub pass: u8,
    pub now: u32,
    pub dt: f32,
    pub em: &'a Emitter,
    pub world: &'a dyn FxWorld,
    q: Lcg,
    r: Lcg,
    s: Lcg,
    pub paint: Paint,
    post: Vec<&'a Collide>,
    pub randomize: bool,
    pub change_flow: Option<&'a str>,
}

impl<'a> Cx<'a> {
    fn new(pass: u8, now: u32, dt: f32, em: &'a Emitter, world: &'a dyn FxWorld, p: &Particle) -> Cx<'a> {
        Cx {
            pass,
            now,
            dt,
            em,
            world,
            q: Lcg::new(p.seeds[0]),
            r: Lcg::new(p.seeds[1]),
            s: Lcg::new(p.seeds[2]),
            paint: Paint::default(),
            post: Vec::new(),
            randomize: false,
            change_flow: None,
        }
    }

    /// The stream an operator of this mask draws from.
    fn rng(&mut self, mask: u8) -> &mut Lcg {
        match mask {
            SIM => &mut self.q,
            PAINT => &mut self.r,
            _ => &mut self.s,
        }
    }
}

/// What a tick asks of the flow after the particle ran.
#[derive(Debug, Default)]
pub(crate) struct After<'a> {
    pub randomize: bool,
    pub change_flow: Option<&'a str>,
}

fn run<'a>(ops: &'a [Op], p: &mut Particle, cx: &mut Cx<'a>) {
    for op in ops {
        let m = op.mask();
        if m & cx.pass != 0 {
            apply(op, m, p, cx);
        }
    }
}

fn sph(phi: f32, th: f32) -> V3 {
    [phi.cos() * th.sin(), phi.sin() * th.sin(), th.cos()]
}

fn apply<'a>(op: &'a Op, m: u8, p: &mut Particle, cx: &mut Cx<'a>) {
    let em = cx.em;
    match op {
        Op::Stage(s) => {
            if let Some(s) = s {
                p.stage = *s;
            }
            p.flags |= PENDING | RESET;
        }
        Op::Delete => p.flags |= PENDING | DELETE,
        Op::Randomize => cx.randomize = true,
        Op::ChangeFlow(n) => cx.change_flow = Some(n),
        Op::Tag { bit, set, ops } => {
            if cx.pass != SIM {
                return;
            }
            let b = 1u8 << bit;
            if *set != (p.tags & b != 0) {
                p.tags ^= b;
                run(&ops.ops, p, cx);
            }
        }
        Op::TestTagged { bit, want, ops } => {
            if (p.tags & (1 << bit) != 0) == *want {
                run(&ops.ops, p, cx);
            }
        }
        Op::TestStage { stage, ops } => {
            if p.stage == *stage {
                run(&ops.ops, p, cx);
            }
        }
        Op::TestAge { t, cmp, born, ops } => {
            let from = if *born { p.born } else { p.stage_ms };
            let age = cx.now.wrapping_sub(from) as i32 as f32 / 1000.0;
            let ok = match cmp {
                Cmp::Ge => age >= t.sample(cx.rng(m)),
                Cmp::Lt => age < t.sample(cx.rng(m)),
                Cmp::Range => age >= t.min() && age <= t.max(),
            };
            if ok {
                run(&ops.ops, p, cx);
            }
        }
        Op::TestSpeed { v, cmp, ops } => {
            let s = len(p.vel);
            let ok = match cmp {
                Cmp::Ge => s >= v.sample(cx.rng(m)),
                Cmp::Lt => s < v.sample(cx.rng(m)),
                Cmp::Range => s >= v.min() && s <= v.max(),
            };
            if ok {
                run(&ops.ops, p, cx);
            }
        }
        Op::TestPosition { inside, radius, ops } => {
            let d = len(sub(p.pos, em.t()));
            if (d < radius.sample(cx.rng(m))) == *inside {
                run(&ops.ops, p, cx);
            }
        }
        Op::TestRandom { p: prob, ops } => {
            if cx.rng(m).unit() < *prob {
                run(&ops.ops, p, cx);
            }
        }
        Op::Split { branches, .. } => {
            if !branches.is_empty() {
                let i = cx.rng(m).below(branches.len() as u32) as usize;
                run(&branches[i], p, cx);
            }
        }
        Op::Animate(a) => animate(a, p, cx),
        Op::PosSphere { r, hollow, angle } => {
            let g = cx.rng(m);
            let phi = g.unit() * TAU;
            let mut rad = r.sample(g);
            if !hollow {
                let u = g.unit();
                rad *= 1.0 - u * u * u;
            }
            p.pos = if (angle - PI).abs() < 1e-6 {
                add(em.t(), mul(sph(phi, g.unit() * PI), rad))
            } else {
                add(em.t(), mul(em.rot(sph(phi, g.unit() * angle)), rad))
            };
        }
        Op::PosCylinder { r, hollow, height } => {
            let g = cx.rng(m);
            let mut rad = r.sample(g);
            if !hollow {
                let u = g.unit();
                rad *= 1.0 - u * u;
            }
            let phi = g.unit() * TAU;
            let h = height.sample(g);
            let z = if h != 0.0 { g.unit() * h } else { 0.0 };
            p.pos = add(em.t(), em.rot([rad * phi.cos(), rad * phi.sin(), z]));
        }
        Op::SpeedRadial { s, axis } => {
            let g = cx.rng(m);
            let v = sub(p.pos, em.t());
            let d = if *axis {
                let z = em.z();
                normalize(sub(v, mul(z, dot(v, z)))).unwrap_or_else(|| {
                    let phi = g.unit() * TAU;
                    em.rot([phi.cos(), phi.sin(), 0.0])
                })
            } else {
                normalize(v).unwrap_or_else(|| {
                    let phi = g.unit() * TAU;
                    let th = g.unit() * PI;
                    em.rot(sph(phi, th))
                })
            };
            let k = s.sample(g);
            p.vel = add(p.vel, mul(d, k));
        }
        Op::SpeedTangent(s) => {
            let k = s.sample(cx.rng(m));
            if let Some(t) = normalize(cross(sub(p.pos, em.t()), em.z())) {
                p.vel = add(p.vel, mul(t, k));
            }
        }
        Op::SpeedCone { s, angle, hollow } => {
            let g = cx.rng(m);
            let phi = g.unit() * TAU;
            let th = if *hollow { *angle } else { g.unit() * angle };
            let k = s.sample(g);
            p.vel = add(p.vel, mul(em.rot(sph(phi, th)), k));
        }
        Op::SpeedOwner => p.vel = add(p.vel, em.vel),
        Op::Damping(tau) => {
            p.vel = if *tau > 0.0 { mul(p.vel, (-cx.dt / tau).exp()) } else { [0.0; 3] };
        }
        Op::Wind(k) => {
            let k = k.sample(cx.rng(m));
            p.pos = add(p.pos, mul(cx.world.wind(), k * cx.dt));
        }
        Op::Attraction { k, axis } => {
            let k = k.sample(cx.rng(m));
            let target = if *axis {
                let z = em.z();
                add(em.t(), mul(z, dot(sub(p.pos, em.t()), z)))
            } else {
                em.t()
            };
            if let Some(d) = normalize(sub(target, p.pos)) {
                p.pos = add(p.pos, mul(d, k * cx.dt));
            }
        }
        Op::ForceTangent(k) => {
            let k = k.sample(cx.rng(m));
            if let Some(t) = normalize(cross(sub(p.pos, em.t()), em.z())) {
                p.pos = add(p.pos, mul(t, k * cx.dt));
            }
        }
        Op::Move { v, local } | Op::Acc { v, local } => {
            let v = zyx(v, cx.rng(m));
            let d = if *local { em.rot(v) } else { v };
            if matches!(op, Op::Move { .. }) {
                p.pos = add(p.pos, mul(d, cx.dt));
            } else {
                p.vel = add(p.vel, mul(d, cx.dt));
            }
        }
        Op::AccZ(k) => p.vel[2] += k.sample(cx.rng(m)) * cx.dt,
        Op::Speed(k) => {
            let s = k.sample(cx.rng(m));
            p.vel = normalize(p.vel).map(|d| mul(d, s)).unwrap_or([0.0, 0.0, s]);
        }
        Op::CollideLand(c) => cx.post.push(c),
        Op::Shape(s) => p.shape = *s,
        Op::Channel { ch, v } => {
            let x = v.sample(cx.rng(m));
            cx.paint.set(*ch, x);
        }
        Op::Color(rgb) => {
            for (i, c) in rgb.iter().enumerate() {
                cx.paint.set(1 + i, *c);
            }
        }
        Op::Brightness(k) => {
            let b = k.sample(cx.rng(m));
            for c in 1..=3 {
                let v = cx.paint.get(c) * b;
                cx.paint.set(c, v);
            }
        }
        Op::Scale(k) => {
            let v = k.sample(cx.rng(m));
            for c in 7..=9 {
                cx.paint.set(c, v);
            }
        }
        Op::ScaleXy(k) => {
            let v = k.sample(cx.rng(m));
            cx.paint.set(7, v);
            cx.paint.set(8, v);
        }
        // Outside animate: frame 0, or -1e38 (the last frame) for [auto].
        Op::AnmFrame { auto } => cx.paint.set(flow::FRAME, if *auto { -1e38 } else { 0.0 }),
    }
}

/// A random vector as the samplers (FUN_100012d0, FUN_100023d0) draw it:
/// z, then y, then x.
fn zyx(v: &[crate::rng::Rp; 3], g: &mut Lcg) -> V3 {
    let z = v[2].sample(g);
    let y = v[1].sample(g);
    [v[0].sample(g), y, z]
}

/// animate: e = seconds since the stage started (+ a random phase with
/// `async`, wrapped with `loop`), t = min(e / D, 1); on_end runs on every
/// evaluation once t reaches 1.
fn animate<'a>(a: &'a Animate, p: &mut Particle, cx: &mut Cx<'a>) {
    let mut e = cx.now.wrapping_sub(p.stage_ms) as i32 as f32 / 1000.0;
    let g = cx.rng(a.mask);
    let d = a.dur.sample(g);
    if a.async_start {
        e += g.unit() * d;
    }
    if a.looped && d > 0.0 {
        e %= d;
    }
    let t = if d > 0.0 { (e / d).min(1.0) } else { 1.0 };
    for en in &a.entries {
        let em = en.mask();
        if em & cx.pass == 0 {
            continue;
        }
        let mut g = *cx.rng(em);
        let scalar = |default: f32, g: &mut Lcg| {
            let from = en.from.map(|r| r.sample(g)).unwrap_or(default);
            let to = en.to.map(|r| r.sample(g)).unwrap_or(from);
            en.func.eval(from, to, t, g)
        };
        match &en.what {
            Anim::Ch(c) => {
                let v = scalar(cx.paint.get(*c), &mut g);
                cx.paint.set(*c, v);
            }
            Anim::Brightness => {
                let b = scalar(1.0, &mut g);
                for c in 1..=3 {
                    let v = cx.paint.get(c) * b;
                    cx.paint.set(c, v);
                }
            }
            Anim::Scale | Anim::ScaleXy => {
                let v = scalar(cx.paint.get(flow::SCALE_X), &mut g);
                let last = if matches!(en.what, Anim::Scale) { 9 } else { 8 };
                for c in 7..=last {
                    cx.paint.set(c, v);
                }
            }
            Anim::AccZ => {
                let v = scalar(0.0, &mut g);
                p.vel[2] += v * cx.dt;
            }
            Anim::Speed => {
                let s = scalar(0.0, &mut g);
                p.vel = normalize(p.vel).map(|d| mul(d, s)).unwrap_or([0.0, 0.0, s]);
            }
            Anim::AnmFrame { reverse, auto } => {
                let f = match (auto, reverse) {
                    (false, false) => t,
                    (false, true) => 1.0 - t,
                    (true, false) => -e,
                    (true, true) => -(d - e).max(1e-5),
                };
                cx.paint.set(flow::FRAME, f);
            }
            Anim::Color { from, to } => {
                for i in 0..3 {
                    let f = from.map(|c| c[i]).unwrap_or(cx.paint.get(1 + i));
                    let tt = to.map(|c| c[i]).unwrap_or(f);
                    let v = en.func.eval(f, tt, t, &mut g);
                    cx.paint.set(1 + i, v);
                }
            }
            Anim::Vector { acc, from, to, local } => {
                // from, then to (each z, y, x: FUN_100023d0), then F per axis.
                let f = from.as_ref().map(|v| zyx(v, &mut g)).unwrap_or([0.0; 3]);
                let tv = zyx(to, &mut g);
                let mut d = [0.0; 3];
                for i in 0..3 {
                    d[i] = en.func.eval(f[i], tv[i], t, &mut g) * cx.dt;
                }
                let d = if *local { cx.em.rot(d) } else { d };
                if *acc {
                    p.vel = add(p.vel, d);
                } else {
                    p.pos = add(p.pos, d);
                }
            }
        }
        *cx.rng(em) = g;
    }
    if t >= 1.0 {
        run(&a.on_end, p, cx);
    }
}

/// collide.land after integration.
fn collide<'a>(c: &'a Collide, p: &mut Particle, cx: &mut Cx<'a>) {
    let w = cx.world;
    let h = w.ground(p.pos[0], p.pos[1]).max(w.water_altitude());
    if !h.is_finite() {
        p.land |= LAND_INIT;
        return;
    }
    if p.pos[2] > h {
        p.land &= !LAND_COLLIDED;
    } else {
        p.pos[2] = h;
        if p.land & LAND_INIT != 0 {
            if p.land & LAND_COLLIDED == 0 {
                p.land |= LAND_COLLIDED;
                let r = c.restitution;
                if c.real_reflection {
                    let (x, y) = (p.pos[0], p.pos[1]);
                    let e = 0.5;
                    let n = normalize([w.ground(x - e, y) - w.ground(x + e, y), w.ground(x, y - e) - w.ground(x, y + e), 2.0 * e])
                        .unwrap_or([0.0, 0.0, 1.0]);
                    let v = p.vel;
                    p.vel = mul(sub(v, mul(n, 2.0 * dot(v, n))), r);
                } else {
                    p.vel = [p.vel[0] * r, p.vel[1] * r, -r * p.vel[2]];
                }
                run(&c.on_collision, p, cx);
            } else {
                p.vel = [0.0; 3];
            }
        }
    }
    p.land |= LAND_INIT;
}

/// Pending flags after a pass: true when the particle was deleted.
fn settle(p: &mut Particle, now: u32) -> bool {
    if p.flags & PENDING != 0 {
        if p.flags & DELETE != 0 {
            p.dead = true;
            return true;
        }
        if p.flags & RESET != 0 {
            p.stage_ms = now;
        }
        p.flags = 0;
    }
    false
}

/// One tick of one particle (FUN_1000f7a0).
pub(crate) fn tick<'a>(f: &'a FlowDef, p: &mut Particle, now: u32, dt: f32, em: &'a Emitter, world: &'a dyn FxWorld) -> After<'a> {
    let mut cx = Cx::new(SIM, now, dt, em, world, p);
    p.shape = None;
    run(&f.common, p, &mut cx);
    if let Some(st) = f.stage(p.stage) {
        run(st, p, &mut cx);
    }
    let after = |cx: &Cx<'a>| After { randomize: cx.randomize, change_flow: cx.change_flow };
    if settle(p, now) {
        return after(&cx);
    }
    p.pos = add(p.pos, mul(p.vel, dt));
    let post = std::mem::take(&mut cx.post);
    for c in post {
        collide(c, p, &mut cx);
    }
    if settle(p, now) {
        return after(&cx);
    }
    if f.local_cs {
        if p.local_init {
            p.pos = em.prev_inv.then(&em.cur).point(p.pos);
        } else {
            p.local_init = true;
        }
    }
    after(&cx)
}

/// A new particle: seeds, then the init block with dt = 1.
pub(crate) fn spawn<'a>(f: &'a FlowDef, now: u32, em: &'a Emitter, world: &'a dyn FxWorld, g: &mut Lcg) -> (Particle, After<'a>) {
    let mut p = Particle::new(em.t(), now, g);
    let mut cx = Cx::new(SIM, now, 1.0, em, world, &p);
    run(&f.init, &mut p, &mut cx);
    settle(&mut p, now);
    (p, After { randomize: cx.randomize, change_flow: cx.change_flow })
}

/// Reseed after `randomize` (0x1000a4e0).
pub(crate) fn reseed(p: &mut Particle, g: &mut Lcg) {
    let s = g.next_u32();
    let r = g.next_u32();
    let q = g.next_u32();
    p.seeds = [q, r, s];
}

/// The paint pass of one particle: its shape and channels.
pub(crate) fn paint(f: &FlowDef, p: &Particle, now: u32, em: &Emitter) -> Option<(u16, Paint)> {
    let si = p.shape?;
    let mut q = *p;
    let mut cx = Cx::new(PAINT, now, 0.0, em, &NoWorld, p);
    run(&f.common, &mut q, &mut cx);
    if let Some(st) = f.stage(q.stage) {
        run(st, &mut q, &mut cx);
    }
    Some((si, cx.paint))
}

/// Spawn position correction for a non-local flow: particle `i` of `n` sits
/// at fraction (i+1)/n along last T -> T and is backdated accordingly.
pub(crate) fn correction(em: &Emitter, i: i32, n: i32) -> (V3, f32) {
    let f = (i + 1) as f32 / n as f32;
    (sub(lerp(em.last_t, em.t(), f), em.t()), 1.0 - f)
}
