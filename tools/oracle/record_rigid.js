// Rigid-body pieces (scene.dll xPhysics, REA decompiles scene-phys/*;
// Majesty2.exe piece extender 0x540f60). Entry/exit hooks only, reads
// memory only. Writes <tmp>/m2oracle-<pid>-rigid.jsonl, floats as u32 bits:
//   {ev:"body", t, sim, e, name, body, mass, inertia:[3], com:[3], m}
//       first SimulateMovement (0x10074fe0) of each simulator (+0x14 the
//       entity, +0x20 the body; body +0x80 mass, +0x84 principal inertia,
//       +0x1b4 centre of mass offset; m = entity matrix +0x30)
//   {ev:"int", t, body, dt, s0, s1, f, imp, sl0, sl1, st, fl, rng}
//       eRigidBody::Integrate 0x10073430 (thiscall, dt): s = body
//       +0x20..+0x7c (position, quaternion w x y z, velocity, angular
//       velocity, +0x60, +0x70) on entry and exit, f = +0x124..+0x13c
//       (force, torque) and imp = +0x184..+0x19c (impulses), g = +0x08..+0x1c
//       (gravity, linear and angular damping) on entry,
//       sl = +0x1c0 sleep timer, st = +0x1f4 stable after
//   {ev:"sb", t, sim, pts, rng0, rng1}  SimulateBody 0x10075eb0: contact
//       points of the ground volumes after (vector 0x101b0998, 16 bytes)
//       p = the first 16 points (x y z), c = the first 16 ground contacts
//       (list 0x101b0988, 32 bytes: point xyz, plane normal xyz, depth)
//   {ev:"cq", t, n, dt}                 contact quant 0x10071210 (n = list
//       size on entry, list at this+0x14, 0x1a4 bytes a contact)
//   {ev:"solve"|"solved", ...}  0x10078fd0 in and out, {ev:"oc"|"ct"}
//       OnContact and the eContact constructor (see the hooks below)
//   {ev:"rest", t, ext, rng}            piece extender 0x540f60 whose
//       +0x8c (at rest) turned on in the call (the synced draw 0x541356)
//   {ev:"ub", t, sim, body, mass, inertia:[3], com:[3], ext:[3]}
//       eSimulatorRigidBody::UpdateBody 0x100751b0 on exit (it reruns on
//       notify 0 and NC_MassChanged 0x12: OnNotify 0x10075610); ext =
//       body +0x1f8 (the volumes' largest point offsets)
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-rigid.jsonl', 'w');
let buf = [];
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const log = (o) => buf.push(JSON.stringify(o));
const scn = Process.getModuleByName('scene.dll');
const s = (va) => scn.base.add(va - 0x10000000);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
const rngVar = Process.getModuleByName('gembase.dll').getExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A');
const rng = () => { const r = rngVar.readPointer(); return [u(r), u(r.add(4))]; };
let quants = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { quants = this.context.ecx; } });
const now = () => { try { return quants ? quants.add(0x40).readU32() : -1; } catch (e) { return -1; } };
const nameOf = (e) => { try { const p = e.add(0x84); return (p.add(0x18).readU32() >= 16 ? p.add(4).readPointer() : p.add(4)).readCString(); } catch (x) { return null; } };
const seen = new Set();
Interceptor.attach(s(0x10074fe0), {
  onEnter() {
    const sim = this.context.ecx, k = sim.toString();
    if (seen.has(k)) return;
    seen.add(k);
    const e = sim.add(0x14).readPointer(), b = sim.add(0x20).readPointer();
    log({ ev: 'body', t: now(), sim: k, e: e.toString(), name: nameOf(e), body: b.toString(), mass: u(b.add(0x80)), inertia: us(b.add(0x84), 3), com: us(b.add(0x1b4), 3), m: us(e.add(0x30), 12) });
  },
});
Interceptor.attach(s(0x10073430), {
  onEnter(a) {
    const b = this.context.ecx;
    this.b = b;
    this.r = { ev: 'int', t: now(), body: b.toString(), dt: a[0].toUInt32(), s0: us(b.add(0x20), 24), f: us(b.add(0x124), 7), imp: us(b.add(0x184), 7), g: us(b.add(0x8), 6), sl0: u(b.add(0x1c0)), fl: [u(b.add(0x1ac)), b.add(0x1b0).readU8()] };
  },
  onLeave() { const b = this.b; this.r.s1 = us(b.add(0x20), 24); this.r.sl1 = u(b.add(0x1c0)); this.r.st = b.add(0x1f4).readU8(); this.r.rng = rng(); log(this.r); },
});
Interceptor.attach(s(0x10075eb0), {
  onEnter() { this.sim = this.context.ecx; this.r0 = rng(); },
  onLeave() {
    let pts = -1, p = [], c = [];
    try {
      const b = s(0x101b0998).readPointer(), e = s(0x101b099c).readPointer();
      pts = b.isNull() ? 0 : e.sub(b).toUInt32() / 16;
      for (let i = 0; i < Math.min(pts, 16); i++) p.push(us(b.add(16 * i), 3));
      const cb = s(0x101b0988).readPointer(), ce = s(0x101b098c).readPointer();
      const n = cb.isNull() ? 0 : ce.sub(cb).toUInt32() / 32;
      for (let i = 0; i < Math.min(n, 16); i++) c.push(us(cb.add(32 * i + 4), 7));
    } catch (x) { /* none */ }
    log({ ev: 'sb', t: now(), sim: this.sim.toString(), pts, p, c, rng0: this.r0, rng1: rng() });
  },
});
Interceptor.attach(s(0x10071210), {
  onEnter(a) {
    const l = this.context.ecx; let n = -1;
    try { const b = l.add(0x14).readPointer(), e = l.add(0x18).readPointer(); n = b.isNull() ? 0 : e.sub(b).toUInt32() / 0x1a4; } catch (x) { /* none */ }
    log({ ev: 'cq', t: now(), n, dt: a[0].toUInt32() });
  },
});
// The solver 0x10078fd0 (cdecl: contacts, n, mode, relax, dt, slop, k):
// on entry every contact's words +0xc0..+0xe8 (bodies, friction,
// restitution, point, depth, normal) and every body's state (+0x08
// gravity, +0x20 position, +0x30 quaternion, +0x40 velocity, +0x50 spin,
// +0x80 mass, +0xc4 inverse world inertia rows); on exit each contact's
// whole record (0x69 words) and the bodies' velocity and spin.
const bodyState = (b) => ({ g: us(b.add(0x8), 3), p: us(b.add(0x20), 3), q: us(b.add(0x30), 4), v: us(b.add(0x40), 3), w: us(b.add(0x50), 3), m: u(b.add(0x80)), ii: us(b.add(0xc4), 12), fl: [u(b.add(0x1ac)), b.add(0x1b0).readU8()] });
Interceptor.attach(s(0x10078fd0), {
  onEnter(a) {
    const c0 = a[0], n = a[1].toInt32();
    const cs = [], bs = {};
    for (let i = 0; i < Math.min(n, 64); i++) {
      const c = c0.add(0x1a4 * i);
      cs.push(us(c.add(0xc0), 11));
      for (const o of [0xc0, 0xc4]) { const b = c.add(o).readPointer(); if (!b.isNull() && !bs[b]) bs[b] = bodyState(b); }
    }
    this.c0 = c0; this.n = n; this.bs = Object.keys(bs);
    log({ ev: 'solve', t: now(), n, mode: a[2].toInt32(), a: [a[3].toUInt32(), a[4].toUInt32(), a[5].toUInt32(), a[6].toUInt32()], cs, bs });
  },
  onLeave() {
    const cs = [], bs = {};
    for (let i = 0; i < Math.min(this.n, 64); i++) cs.push(us(this.c0.add(0x1a4 * i), 0x69));
    for (const k of this.bs) { const b = ptr(k); bs[k] = { v: us(b.add(0x40), 3), w: us(b.add(0x50), 3) }; }
    log({ ev: 'solved', t: now(), cs, bs });
  },
});
// eSimulatorRigidBody::OnContact 0x100758f0 (thiscall: point, normal,
// depth, land material, volume material) and the eContact it makes
// (ctor 0x10070a80: bodies, point, normal, depth, friction, restitution).
Interceptor.attach(s(0x100758f0), {
  onEnter(a) { log({ ev: 'oc', t: now(), sim: this.context.ecx.toString(), p: us(a[0], 3), n: us(a[1], 3), d: a[2].toUInt32(), ml: a[3].toString(), mv: a[4].toString() }); },
});
Interceptor.attach(s(0x10070a80), {
  onEnter(a) { log({ ev: 'ct', t: now(), b0: a[0].toString(), b1: a[1].toString(), d: a[4].toUInt32(), mu: a[5].toUInt32(), e: a[6].toUInt32() }); },
});
Interceptor.attach(ptr(0x540f60), {
  onEnter() { this.x = this.context.ecx; this.r0 = this.x.add(0x8c).readU8(); },
  onLeave() { if (!this.r0 && this.x.add(0x8c).readU8()) log({ ev: 'rest', t: now(), ext: this.x.toString(), rng: rng() }); },
});
Interceptor.attach(s(0x100751b0), {
  onEnter() { this.sim = this.context.ecx; },
  onLeave() {
    const b = this.sim.add(0x20).readPointer();
    if (!b.isNull()) log({ ev: 'ub', t: now(), sim: this.sim.toString(), body: b.toString(), mass: u(b.add(0x80)), inertia: us(b.add(0x84), 3), com: us(b.add(0x1b4), 3), ext: us(b.add(0x1f8), 3) });
  },
});
log({ ev: 'start', scene: scn.base.toString() });
