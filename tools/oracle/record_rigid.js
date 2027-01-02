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
//       OnContact and the eContact constructor 0x10070a80 (thiscall: bodies,
//       point p, normal n, depth d, friction mu, restitution e) [O REA]
//   {ev:"rest", t, ext, rng}            piece extender 0x540f60 whose
//       +0x8c (at rest) turned on in the call (the synced draw 0x541356)
//   {ev:"ub", t, sim, body, mass, inertia:[3], com:[3], ext:[3]}
//       eSimulatorRigidBody::UpdateBody 0x100751b0 on exit (it reruns on
//       notify 0 and NC_MassChanged 0x12: OnNotify 0x10075610); ext =
//       body +0x1f8 (the volumes' largest point offsets)
//   {ev:"ovl", t, e, name, id, b, own, o, oname, oid, ob, oown, how, n}
//       BuildingPiece notify 0x5416d0 (thiscall: ECX = the extender) when
//       its refusal list (+0x1c..+0x20, u16 entity ids) changed: this
//       piece (owner e, +0xa8 id, broken +0x3a, building +0x40 → own), the
//       other entity of the NC_Overlap (notify +0xc → +0x14: o, its id,
//       its BuildingPiece's broken ob and building oown, null when it has
//       none; 0x417850), how = "push" (the list grew) or "reuse" (a slot
//       changed), n = the list's length after
//   {ev:"ovq", ...same}  the same for a notify whose first u32 is 0x1e
//       (NC_Overlap) with the list unchanged, once per pair and flags
//   {ev:"brk", t, ext, e, j:[3], hit:[3], pos:[3]}  piece break 0x53fdb0
//       (thiscall: impulse, hit point) on entry, the piece's position
//   {ev:"imp", t, e, at:[3], j:[3], ra}  xEntity::ImpulsiveForce 0x1005d580
//       (cdecl: entity, point, impulse) on entry
//   {ev:"pend", t, ext, ra, z, low, op}  SimulationEnd by the piece
//       extender (0x5400a0) on entry: its return address (0x541356's draw
//       or the height test at the end of 0x540f60), the piece's z (+0x5c),
//       the threshold exe 0x00a0b84c and the opacity +0x28
//   {ev:"mp", t, e, cw:[3], m:[12]}  0x100766f0 entry: the centre in world
//       space and the entity matrix UpdateBody inverts
//   {ev:"mv", t, v, w:[12], inv:[12], dens, cub, np, p0:[3]}  each volume
//       0x100766f0 turns into entity space (its 0x10019690 call: arg 1 =
//       volume +0x20, the world UpdateTransform made; arg 2 = the inverse):
//       the volume, its density (+0xc → +0x84), its object's cubature
//       (+0x1c → +0x1c), random point count and first point
//   {ev:"col", t, n, e0, e1, rv, pen:[7]}  eVolume::Collide 0x10091b20
//       (static cdecl: volume, volume, ePenetration*), +0x18 the volume's
//       bone (0x10091a60 [O REA]; e0/e1 keep the old field names);
//       pen = point, normal, depth on exit; v0/v1 the volumes (an `mv`
//       row's v, after its entity's `mp` row, names the owner), w0/w1 the
//       volumes' world positions (+0x44, as 0x10076610 sums them), o0/o1
//       the shape objects (+0x1c)
//   {ev:"pr", t, e0, e1, n0, n1}  the pair routine 0x10053ed0 (fastcall:
//       ECX = pair, [0] and [1] its entities) on entry, so col rows that
//       follow belong to that pair in that order
//   {ev:"cl", t, q, o, f, a, b6q, b6o, ra, rv}  eCollisionProcessor::Collide
//       0x10054760 (thiscall: querying entity q, eCollisionPoint* with
//       +0 the flag f, +4 the point's area a, a +8 its entity o) when q or
//       o is a broken entity: b6q/b6o = entity +0xb6 bit 0 (Collide's
//       dedup test on f != 0), ra = the caller (the query loop), rv = the
//       number of `pr` rows logged inside (a pair made or not)
//   {ev:"au", t, op, a, o, name, f, m:[2], vt, box:[6]}  a broken entity's
//       area put in the storage, op "ins" (eStorage::Insert 0x1010d600)
//       or "upd" (eStorage::Update 0x1010d2f0), thiscall (area) [O REA]:
//       a = the area (+8 its entity o), f = its flags +0x14, m = its masks
//       +0xc/+0x10, vt = its shape's (+4) vtable (module offset) and box =
//       the shape's +4..+0x18 on exit (what GetIntervals 0x10109ff0
//       reads); the `cl` rows' partner areas carry the same as ab/af/avt
//   {ev:"isx", t, n, a:{vt,p}, b:{vt,p}, ma:[12], mb:[12], rv, pen:[7]}
//       traceable.dll xTraceable::Intersecting 0x1000bd70 (objA, objB,
//       Matrix34 A, B, ePenetration*): vt = the shape's vtable (module
//       offset), p = its +0x38..+0x40 (box half sizes; cylinder half height
//       and radius; sphere radius), a polyhedron's verts (+0x50..+0x54, at
//       most 64) as v; the first 20000 calls
//   {ev:"dirs", d:[126]}  the 42 directions at traceable 0x100128c0 (filled
//       at load), once, after the first Intersecting
//   body-body contacts: "ct" rows with b1 not null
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
  onEnter(a) { log({ ev: 'ct', t: now(), b0: a[0].toString(), b1: a[1].toString(), p: us(a[2], 3), n: us(a[3], 3), d: a[4].toUInt32(), mu: a[5].toUInt32(), e: a[6].toUInt32() }); },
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
// 0x100766f0 (thiscall: world centre*, entity matrix*, entity) on entry:
// UpdateBody's per-instance inputs [O].
Interceptor.attach(s(0x100766f0), {
  onEnter(a) {
    try { log({ ev: 'mp', t: now(), e: a[2].toString(), cw: us(a[0], 3), m: us(a[1], 12) }); } catch (e) {}
  },
});
// 0x10019690 called from inside 0x100766f0 (0x100766f0..0x10076a30).
const mpLo = s(0x100766f0), mpHi = s(0x10076a30);
Interceptor.attach(s(0x10019690), {
  onEnter(a) {
    const ra = this.returnAddress;
    if (ra.compare(mpLo) < 0 || ra.compare(mpHi) >= 0) return;
    try {
      const v = a[1].sub(0x20), o = v.add(0x1c).readPointer(), pb = o.add(0x10).readPointer();
      const np = pb.isNull() ? 0 : o.add(0x14).readPointer().sub(pb).toInt32() / 12;
      log({ ev: 'mv', t: now(), v: v.toString(), w: us(a[1], 12), inv: us(a[2], 12), dens: u(v.add(0xc).readPointer().add(0x84)), cub: u(o.add(0x1c)), np, p0: np ? us(pb, 3) : null });
    } catch (e) {}
  },
});
const safe = (p) => { try { return us(p, 3); } catch (e) { return null; } };
// eExtender::Owner (scene.dll export) is MOV EAX, [ECX+0x14] [O REA].
const ownerOf = (ext) => { try { return ext.add(0x14).readPointer(); } catch (e) { return null; } };
// BuildingPiece notify 0x5416d0: NC_Overlap grows the refusal list
// IgnoreContact 0x53e5a0 reads [O REA].
const bpOf = new NativeFunction(ptr(0x417850), 'pointer', ['pointer']);
const idList = (x) => { const a = [], b = x.add(0x1c).readPointer(), e = x.add(0x20).readPointer(); for (let p = b; p.compare(e) < 0 && a.length < 256; p = p.add(2)) a.push(p.readU16()); return a; };
const ovqSeen = new Set();
Interceptor.attach(ptr(0x5416d0), {
  onEnter(a) {
    try {
      const x = this.context.ecx;
      this.x = x; this.l0 = idList(x); this.n = a[0];
    } catch (e) { this.x = null; }
  },
  onLeave() {
    if (!this.x) return;
    try {
      const x = this.x, l1 = idList(x);
      const changed = l1.length !== this.l0.length || l1.some((v, i) => v !== this.l0[i]);
      let kind = null;
      try { kind = this.n.readU32(); } catch (e) {}
      if (!changed && kind !== 0x1e) return;
      const e = ownerOf(x);
      let o = null;
      try { o = this.n.add(0xc).readPointer().add(0x14).readPointer(); } catch (err) {}
      let obp = null;
      try { if (o && !o.isNull()) { obp = bpOf(o); if (obp.isNull()) obp = null; } } catch (err) {}
      const r = {
        ev: changed ? 'ovl' : 'ovq', t: now(), e: e ? e.toString() : null, name: e ? nameOf(e) : null, id: e ? e.add(0xa8).readU16() : null,
        b: x.add(0x3a).readU8(), own: x.add(0x40).readPointer().toString(),
        o: o ? o.toString() : null, oname: o ? nameOf(o) : null, oid: o ? o.add(0xa8).readU16() : null,
        ob: obp ? obp.add(0x3a).readU8() : null, oown: obp ? obp.add(0x40).readPointer().toString() : null,
        how: changed ? (l1.length > this.l0.length ? 'push' : 'reuse') : null, n: l1.length, l: changed ? l1 : undefined,
      };
      if (!changed) {
        const k = [r.e, r.o, r.b, r.ob].join();
        if (ovqSeen.has(k)) return;
        ovqSeen.add(k);
      }
      log(r);
    } catch (e) {}
  },
});
Interceptor.attach(ptr(0x53fdb0), {
  onEnter(a) {
    const x = this.context.ecx, e = ownerOf(x);
    if (e) broken.add(e.toString());
    log({ ev: 'brk', t: now(), ext: x.toString(), e: e ? e.toString() : null, name: e ? nameOf(e) : null, j: safe(a[0]), hit: safe(a[1]), pos: e ? us(e.add(0x54), 3) : null, rng: rng() });
  },
});
Interceptor.attach(s(0x1005d580), {
  onEnter(a) { log({ ev: 'imp', t: now(), e: a[0].toString(), at: us(a[1], 3), j: us(a[2], 3), ra: this.returnAddress.toString() }); },
});
Interceptor.attach(ptr(0x5400a0), {
  onEnter() {
    const x = this.context.ecx, e = ownerOf(x);
    log({ ev: 'pend', t: now(), ext: x.toString(), ra: this.returnAddress.toString(), z: e ? u(e.add(0x5c)) : null, low: u(ptr(0xa0b84c)), op: u(x.add(0x28)), rng: rng() });
  },
});
// eVolume::Collide 0x10091b20 and traceable.dll's Intersecting
// 0x1000bd70: the body-body contact inputs and outputs [O]; m1 is the
// second volume's whole world matrix (+0x20: UpdateTransform 0x10091a60,
// the volume's frame times its bone's world matrix), for partners whose
// volumes follow an animated skeleton (units), f1 the volume def's
// model frame (+0xc -> +0x50), which names it among the model's volumes.
let ncol = 0, nisx = 0, dirsDone = false;
Interceptor.attach(s(0x10091b20), {
  onEnter(a) {
    this.n = ++ncol;
    try {
      this.e0 = a[0].add(0x18).readPointer().toString(); this.e1 = a[1].add(0x18).readPointer().toString();
      this.x = { v0: a[0].toString(), v1: a[1].toString(), w0: us(a[0].add(0x44), 3), w1: us(a[1].add(0x44), 3), m1: us(a[1].add(0x20), 12), f1: us(a[1].add(0xc).readPointer().add(0x50), 12), o0: a[0].add(0x1c).readPointer().toString(), o1: a[1].add(0x1c).readPointer().toString() };
    } catch (e) {}
    this.pen = a[2];
  },
  onLeave(rv) {
    const r = rv.toInt32() & 0xff;
    let pen = null;
    if (r) { try { pen = us(this.pen, 7); } catch (e) {} }
    log(Object.assign({ ev: 'col', t: now(), n: this.n, e0: this.e0, e1: this.e1, rv: r, pen }, this.x || {}));
  },
});
// FUN_10053c50 (fastcall: ECX = the pair 0x10053ed0 fills) runs once per
// volume hit and makes the contact [O REA]. On entry: the pair's entities
// [0]/[1] (e0/e1) and their +0x54 positions (p0/p1), the hit volumes
// [0x14]/[0x15] (v0/v1) with their +4 ability words (f0/f1), [0x16] (g:
// both colliders' +4 flags), [0x17..0x19] (dir: normalised p1 - p0) and
// the penetration normal [0x20..0x22] (n); on exit [0x24]/+0x91 (o0/o1).
// `va` holds the VA_CONTACT/VA_OVERLAP bit numbers (scene.dll exports).
//   {ev:"hit", t, e0, e1, p0, p1, v0, v1, f0, f1, g, dir, n, o0, o1}
const vaBit = (n) => { try { return scn.getExportByName(n).readS32(); } catch (e) { return null; } };
log({ ev: 'va', contact: vaBit('?VA_CONTACT@xEntity@@3UeId2@?$eFlexibleFlags@VeVolume@xEntity@@V?$eSolidStorage@KH@xFlexibleFlags@@@xFlexibleFlags@@B'), overlap: vaBit('?VA_OVERLAP@xEntity@@3UeId2@?$eFlexibleFlags@VeVolume@xEntity@@V?$eSolidStorage@KH@xFlexibleFlags@@@xFlexibleFlags@@B') });
Interceptor.attach(s(0x10053c50), {
  onEnter() {
    const q = this.context.ecx;
    this.r = null;
    try {
      const e0 = q.readPointer(), e1 = q.add(4).readPointer();
      if (!broken.has(e0.toString()) && !broken.has(e1.toString())) return;
      const v0 = q.add(0x50).readPointer(), v1 = q.add(0x54).readPointer();
      this.q = q;
      this.r = { ev: 'hit', t: now(), e0: e0.toString(), e1: e1.toString(), p0: us(e0.add(0x54), 3), p1: us(e1.add(0x54), 3), v0: v0.toString(), v1: v1.toString(), f0: v0.add(4).readU32(), f1: v1.add(4).readU32(), g: q.add(0x58).readU8(), dir: us(q.add(0x5c), 3), n: us(q.add(0x80), 3) };
    } catch (e) {}
  },
  onLeave() {
    if (!this.r) return;
    try { this.r.o0 = this.q.add(0x90).readU8(); this.r.o1 = this.q.add(0x91).readU8(); this.r.i0 = this.q.add(0x92).readU8(); this.r.i1 = this.q.add(0x93).readU8(); } catch (e) {}
    log(this.r);
  },
});
// The pair's +0x92/+0x93 (i0/i1 in hit rows) are the processor's
// IgnoreContact(e0, e1) and (e1, e0), taken when 0x10054680 builds the
// pair [O REA]; a side that ignores is not simulated for the hit, so a
// piece that ignores a standing piece makes no contact with it.
// Game::M2CollisionProcessor overrides IgnoreContact (Majesty2.exe
// 0x53e5a0, thiscall a, b): the scene.dll rule, else true when both have
// zones data and either's +0xa8 id is in the processor's +0x1c list
// (0x53e700) [O REA]. Logged when a or b is a broken piece:
//   {ev:"ign", t, a, b, ta, tb, fa, fb, rv}  ta/tb = +0xa8 (u16),
//       fa/fb = +0xb4 (the scene.dll rule's bits 24 and 14)
// The zones data's collider (eZones::FastId slot of entity +0xa0, then
// +0xc0, as IgnoreContact 0x100535f0 reads it [O REA]): ca/cb = [ptr,
// +4, +7, +0x28 id byte, +8 mask lo, hi, +0x18 mask lo, hi]. FastId's
// value is taken from its first return, then the hook is dropped.
let fid = null;
const fidHook = Interceptor.attach(scn.getExportByName('?FastId@eZones@xEntity@@SAHXZ'), { onLeave(rv) { if (fid === null) { fid = rv.toInt32(); setTimeout(() => fidHook.detach(), 0); } } });
const collider = (e) => {
  if (fid === null) return null;
  try {
    const z = e.add(0xa0).readPointer(); if (z.isNull()) return null;
    const a0 = z.add(0x14).readPointer(), a1 = z.add(0x18).readPointer();
    if (a0.isNull() || fid >= a1.sub(a0).toInt32() / 4) return null;
    const zd = a0.add(fid * 4).readPointer(), c = zd.add(0xc0).readPointer();
    return [c.toString(), c.add(4).readU8(), c.add(7).readU8(), c.add(0x28).readU8(), c.add(8).readU32(), c.add(0xc).readU32(), c.add(0x18).readU32(), c.add(0x1c).readU32()];
  } catch (err) { return null; }
};
Interceptor.attach(ptr(0x53e5a0), {
  onEnter(a) {
    this.r = null;
    try {
      if (!broken.has(a[0].toString()) && !broken.has(a[1].toString())) return;
      this.r = { ev: 'ign', t: now(), a: a[0].toString(), b: a[1].toString(), ta: a[0].add(0xa8).readU16(), tb: a[1].add(0xa8).readU16(), fa: a[0].add(0xb4).readU32(), fb: a[1].add(0xb4).readU32(), ca: collider(a[0]), cb: collider(a[1]) };
    } catch (e) {}
  },
  onLeave(rv) { if (this.r) { this.r.rv = rv.toInt32() & 0xff; log(this.r); } },
});
// eCollisionProcessor::Collide 0x10054760 [O REA]: which entity queries.
const broken = new Set();
let npr = 0;
Interceptor.attach(s(0x10054760), {
  onEnter(a) {
    this.on = false;
    try {
      const q = a[0], pt = a[1], ar = pt.add(4).readPointer(), o = ar.isNull() ? ptr(0) : ar.add(8).readPointer();
      if (!broken.has(q.toString()) && !broken.has(o.toString())) return;
      const b6 = (e) => (e.isNull() ? null : e.add(0xb6).readU8() & 1);
      this.on = true; this.p0 = npr;
      this.r = { ev: 'cl', t: now(), q: q.toString(), o: o.toString(), f: pt.readS32(), a: ar.toString(), b6q: b6(q), b6o: b6(o), ra: '0x' + this.returnAddress.sub(scn.base).add(0x10000000).toString(16) };
      if (!ar.isNull()) { try { const sh = ar.add(4).readPointer(); this.r.af = ar.add(0x14).readU32(); this.r.avt = '0x' + sh.readPointer().sub(scn.base).add(0x10000000).toString(16); this.r.ab = us(sh.add(4), 6); } catch (e) {} }
    } catch (e) {}
  },
  onLeave() { if (this.on) { this.r.rv = npr - this.p0; log(this.r); } },
});
// A broken entity's areas into the storage (thiscall: area) [O REA].
for (const [va, op] of [[0x1010d600, 'ins'], [0x1010d2f0, 'upd']]) {
  Interceptor.attach(s(va), {
    onEnter(a) {
      this.ar = null;
      try { const ar = a[0], o = ar.add(8).readPointer(); if (broken.has(o.toString())) { this.ar = ar; this.o = o; } } catch (e) {}
    },
    onLeave() {
      if (!this.ar) return;
      try {
        const ar = this.ar, sh = ar.add(4).readPointer();
        log({ ev: 'au', t: now(), op, a: ar.toString(), o: this.o.toString(), name: nameOf(this.o), f: ar.add(0x14).readU32(), m: [ar.add(0xc).readU32(), ar.add(0x10).readU32()], vt: '0x' + sh.readPointer().sub(scn.base).add(0x10000000).toString(16), box: us(sh.add(4), 6) });
      } catch (e) {}
    },
  });
}
// 0x10053ed0 (fastcall, ECX = the pair: [0], [1] its entities) [O REA].
Interceptor.attach(s(0x10053ed0), {
  onEnter() {
    try {
      const p = this.context.ecx, e0 = p.readPointer(), e1 = p.add(4).readPointer();
      npr++;
      log({ ev: 'pr', t: now(), e0: e0.toString(), e1: e1.toString(), n0: e0.isNull() ? null : nameOf(e0), n1: e1.isNull() ? null : nameOf(e1) });
    } catch (e) {}
  },
});
const trc = Process.getModuleByName('traceable.dll');
const tr = (va) => trc.base.add(va - 0x10000000);
const shapeOf = (o) => {
  try {
    const vt = o.readPointer(), r = { vt: '0x' + vt.sub(trc.base).add(0x10000000).toString(16), p: us(o.add(0x38), 3) };
    const b = o.add(0x50).readPointer(), e = o.add(0x54).readPointer();
    const n = e.sub(b).toInt32() / 12;
    if (n > 0 && n <= 64 && !b.isNull()) r.v = us(b, n * 3);
    return r;
  } catch (x) { return null; }
};
Interceptor.attach(tr(0x1000bd70), {
  onEnter(a) {
    this.n = ++nisx;
    if (this.n > 20000) return;
    try { this.o = { a: shapeOf(a[0]), b: shapeOf(a[1]), ma: us(a[2], 12), mb: us(a[3], 12) }; } catch (e) {}
    this.pen = a[4];
  },
  onLeave(rv) {
    if (!dirsDone) { dirsDone = true; try { log({ ev: 'dirs', d: us(tr(0x100128c0), 126) }); } catch (e) {} }
    if (this.n > 20000 || !this.o) return;
    const r = rv.toInt32() & 0xff;
    let pen = null;
    if (r) { try { pen = us(this.pen, 7); } catch (e) {} }
    log(Object.assign({ ev: 'isx', t: now(), n: this.n, rv: r, pen }, this.o));
  },
});
log({ ev: 'start', scene: scn.base.toString(), low: u(ptr(0xa0b84c)) });
