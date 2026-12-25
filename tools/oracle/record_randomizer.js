// Record RandomizeALL (0x41c960) with the randomizer mode forced on: the
// order of its three passes and the synced draws each makes, every entity
// move and copy, every zone placement try, intersection test and zone move
// (docs/gaps.md row "Randomizer mode"). Load after background.js and BEFORE
// startmission.js: the passes run once, on event 0x331e as the mission
// starts. The profile's randomizer boxes are not touched: the handler
// 0x41ca30 reads the mode byte at its this+0x38, and this script sets that
// byte as the handler is entered (FORCE below).
//
// Hooks (REA, Majesty2.exe decompile-all and procedure_assembly):
//   0x41ca30 handler (thiscall, event): mode byte at ecx+0x38
//   0x41c960 RandomizeALL; 0x41b3f0 copies; 0x41bfd0 moves; 0x41c110 zones
//   0x41b1c0 (entity, Vec3*) entity move
//   0x63ea50 (kingdom descriptor) the castle the zone pass uses
//   0x411cc0 (out, raw, nationality, pos*, near, far) place pick
//   0x41d170 ("Intersecting", area, circle, intersector) no-build test
//   0x41b6d0 (ecx manager, zone) zone move: centre before and after
//   xEntity::Delete (scene.dll export) inside 0x41b6d0: the trees cleared
// The synced generator: IAT 0x87d0d0 -> variable, synced object at +0x550
// (+0 state, +4 counter), as record_rng.js.
//
// Writes <tmp>/m2oracle-<pid>-randomizer.jsonl:
//   {ev:"force", t, was}                 the mode byte before forcing
//   {ev:"enter"|"leave", f, t, c, s}     a pass, with counter and state
//   {ev:"move", t, c, e, name, from, to}
//   {ev:"castle", t, e, name, pos}
//   {ev:"pick", t, c0, c1, pos, near, far, out}
//   {ev:"isect", t, c, r}
//   {ev:"zone", t, c0, c1, zone, id, idhex, from, to, deleted}
// Positions are floats rounded to 1e-3; near/far raw f32 too.
'use strict';
const FORCE = true;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-randomizer.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
const synced = ptr(0x87d0d0).readPointer().add(0x550);
const cnt = () => synced.add(4).readU32();
const st = () => synced.readU32();
const r3 = (v) => Math.round(v * 1000) / 1000;
const v3 = (p) => { try { return [r3(p.readFloat()), r3(p.add(4).readFloat()), r3(p.add(8).readFloat())]; } catch (e) { return null; } };
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const hex = (p, n) => { try { return Array.from(new Uint8Array(p.readByteArray(n))).map((b) => b.toString(16).padStart(2, '0')).join(''); } catch (e) { return null; } };

Interceptor.attach(ptr(0x41ca30), { onEnter() {
  const b = this.context.ecx.add(0x38);
  const was = b.readU8();
  if (FORCE && was === 0) b.writeU8(1);
  log({ ev: 'force', t: now(), was });
} });
const passes = { 0x41c960: 'all', 0x41b3f0: 'copies', 0x41bfd0: 'moves', 0x41c110: 'zones' };
for (const a of Object.keys(passes)) {
  const f = passes[a];
  Interceptor.attach(ptr(Number(a)), {
    onEnter() { log({ ev: 'enter', f, t: now(), c: cnt(), s: st() }); },
    onLeave() { log({ ev: 'leave', f, t: now(), c: cnt(), s: st() }); },
  });
}
Interceptor.attach(ptr(0x41b1c0), { onEnter(a) {
  const e = a[0];
  log({ ev: 'move', t: now(), c: cnt(), e: e.toString(), name: nameOf(e), from: v3(e.add(0x54)), to: v3(a[1]) });
} });
Interceptor.attach(ptr(0x63ea50), { onLeave(r) {
  log({ ev: 'castle', t: now(), e: r.toString(), name: r.isNull() ? null : nameOf(r), pos: r.isNull() ? null : v3(r.add(0x54)) });
} });
Interceptor.attach(ptr(0x411cc0), {
  onEnter(a) { this.o = a[0]; this.c0 = cnt(); this.pos = v3(a[3]); this.near = a[4].toUInt32(); this.far = a[5].toUInt32(); },
  onLeave() {
    const f = (u) => { const b = new ArrayBuffer(4); new DataView(b).setUint32(0, u, true); return r3(new DataView(b).getFloat32(0, true)); };
    log({ ev: 'pick', t: now(), c0: this.c0, c1: cnt(), pos: this.pos, near: f(this.near), far: f(this.far), nearbits: this.near, farbits: this.far, out: v3(this.o) });
  },
});
Interceptor.attach(ptr(0x41d170), { onLeave(r) { log({ ev: 'isect', t: now(), c: cnt(), r: r.toInt32() & 0xff }); } });
let inZone = null;
Interceptor.attach(ptr(0x41b6d0), {
  onEnter(a) {
    const z = a[0];
    inZone = { ev: 'zone', t: now(), c0: cnt(), zone: z.toString(), id: stdString(z.add(0x38)), idhex: hex(z.add(0x38), 0x1c), from: v3(z.add(0x20)), deleted: [] };
    this.z = z;
  },
  onLeave() {
    if (!inZone) return;
    inZone.to = v3(this.z.add(0x20));
    inZone.c1 = cnt();
    log(inZone);
    inZone = null;
  },
});
for (const x of scn.enumerateExports().filter((x) => x.type === 'function' && x.name.indexOf('?Delete@xEntity@@') >= 0)) {
  Interceptor.attach(x.address, { onEnter(a) { if (inZone) inZone.deleted.push(nameOf(a[0])); } });
}
log({ ev: 'hooks', force: FORCE, counter: cnt() });
send({ randomizer: 'recording' });
