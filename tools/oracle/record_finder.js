// Record the building spawn place finder (Game::BuildingSpawnPlaceFinder,
// docs/gameplay.md section 8.4.2 items 1, 2 and 6): requests with the
// spiral table before and after the reshuffle, the quants, every place test
// with its answers, and the deliveries. Load once a mission is in
// GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-finder.jsonl, one object per line; floats are
// raw u32 bits, tables are [dx0, dy0, dx1, dy1, ...]:
//   {ev:"add", f, alt, na, nb, ok}            0x6852a0 (after its "req")
//   {ev:"req", req, origin:[3], rem, alt, turn, angle?, probe, clip:[4],
//    bounds:[4], n0, before, built?, n1, after, rng0, rngs, rng1, std0,
//    stds, std1}
//       the request ctor 0x6859b0; n0/n1 and before/after are the used
//       table (A 0xad0bf8, B 0xad4880) on entry and exit, built the table
//       this request built (at 0x685bf4, before its first shuffle); rng*
//       / std* are the synced and the std generator on entry, when the
//       shuffle starts (0x685bf4) and on exit; angle is the probe turn
//       st(turn * pi/180) when the probe was turned; bounds are +0x64,
//       +0x68, +0x5c, +0x60 (min x, min y, max x, max y)
//   {ev:"quant", f, na, nb}                   0x685110, only with requests
//   {ev:"fits", req, pos:[2], fit, nb?, ns?, ok}
//       0x684ca0 from the step: probe fit 0x5420a0, buildings 0x5387c0
//       and sewers 0x53cdd0 (both only when the probe fits)
//   {ev:"deliver", req, pos:[3], at}          the callback call
//   {ev:"step", req, cur0, done0, cur1, done1} 0x684e00 on leave
'use strict';
const MAX = 20000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-finder.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const f3 = (p) => [u(p), u(p.add(4)), u(p.add(8))];
const rngAt = (o) => [u(o), u(o.add(4))];
const synced = () => rngAt(ptr(0x87d0d0).readPointer().readPointer());
const std = () => rngAt(ptr(0x87d07c).readPointer());
const TA = ptr(0xad0bf8), TB = ptr(0xad4880);
const table = (t) => {
  const c = u(t);
  const k = Math.min(c, 0x790) * 2;
  return [c, k ? Array.from(new Int32Array(t.add(4).readByteArray(k * 4))) : []];
};
const tid = () => Process.getCurrentThreadId();
const curReq = {}, curFits = {};

Interceptor.attach(ptr(0x6852a0), {
  onEnter() {
    const sp = this.context.esp;
    this.f = this.context.ecx;
    this.rec = { ev: 'add', f: this.f.toString(), alt: sp.add(0x18).readU8(), na: u(this.f.add(0x10)), nb: u(this.f.add(0x54)) };
  },
  onLeave(r) {
    this.rec.ok = r.toInt32() & 0xff;
    emit(this.rec);
  },
});

Interceptor.attach(ptr(0x6859b0), {
  onEnter() {
    const sp = this.context.esp;
    const alt = sp.add(0x18).readU8();
    this.t = alt ? TB : TA;
    const [n0, before] = table(this.t);
    this.req = this.context.ecx;
    this.rec = {
      ev: 'req', req: this.req.toString(), origin: f3(sp.add(8).readPointer()), rem: u(sp.add(0xc)), alt, turn: u(sp.add(0x1c)),
      n0, before, rng0: synced(), std0: std(),
    };
    curReq[tid()] = this.rec;
  },
  onLeave() {
    const r = this.rec;
    delete curReq[tid()];
    const q = this.req;
    r.probe = u(q.add(0x28));
    r.bounds = [u(q.add(0x64)), u(q.add(0x68)), u(q.add(0x5c)), u(q.add(0x60))];
    const [n1, after] = table(this.t);
    r.n1 = n1; r.after = after;
    r.rng1 = synced(); r.std1 = std();
    emit(r);
  },
});
// mov ecx, [edi] (edi = the used table): the table is built and the
// reshuffle starts. Making the probe can draw (xRnd::std), so both
// generators are logged here too; a table built by this request is dumped.
Interceptor.attach(ptr(0x685bf4), function () {
  const r = curReq[tid()];
  if (!r) return;
  r.rngs = synced(); r.stds = std();
  if (r.n0 === 0) r.built = table(this.context.edi)[1];
});
// fld [eax+8]: eax = the map clipper rectangle.
Interceptor.attach(ptr(0x685a3f), function () {
  const r = curReq[tid()];
  if (r && !r.clip) { const e = this.context.eax; r.clip = [u(e), u(e.add(4)), u(e.add(8)), u(e.add(0xc))]; }
});
// After fstp [esp+0x18]: the probe turn angle.
Interceptor.attach(ptr(0x685ace), function () {
  const r = curReq[tid()];
  if (r) r.angle = u(this.context.esp.add(0x18));
});

Interceptor.attach(ptr(0x685110), function () {
  const f = this.context.ecx;
  const na = u(f.add(0x10)), nb = u(f.add(0x54));
  if (na + nb) emit({ ev: 'quant', f: f.toString(), na, nb });
});

Interceptor.attach(ptr(0x684e00), {
  onEnter() {
    this.req = this.context.ecx;
    this.cur0 = u(this.req.add(0x2c));
    this.done0 = this.req.add(0x34).readU8();
  },
  onLeave() {
    const q = this.req;
    emit({ ev: 'step', req: q.toString(), cur0: this.cur0, done0: this.done0, cur1: u(q.add(0x2c)), done1: q.add(0x34).readU8() });
  },
});

const FROM_STEP = [0x684e3a, 0x684f17];
Interceptor.attach(ptr(0x684ca0), {
  onEnter() {
    this.on = FROM_STEP.indexOf(this.returnAddress.toInt32()) >= 0;
    if (!this.on) return;
    const p = this.context.esp.add(4).readPointer();
    this.rec = { ev: 'fits', req: this.context.ecx.toString(), pos: [u(p), u(p.add(4))] };
    curFits[tid()] = this.rec;
  },
  onLeave(r) {
    if (!this.on) return;
    delete curFits[tid()];
    this.rec.ok = r.toInt32() & 0xff;
    emit(this.rec);
  },
});
const sub = (addr, ret, key, byte) => Interceptor.attach(ptr(addr), {
  onEnter() { this.rec = this.returnAddress.toInt32() === ret ? curFits[tid()] : null; },
  onLeave(r) { if (this.rec) this.rec[key] = byte ? r.toInt32() & 0xff : r.toInt32() >>> 0; },
});
sub(0x5420a0, 0x684cd7, 'fit', true);
sub(0x5387c0, 0x684cf9, 'nb', false);
sub(0x53cdd0, 0x684d0f, 'ns', false);

// Deliveries, each just after the land altitude is stored as the z of the
// position handed to the callback (esi = the request): 0x684d40 (the
// origin on the first step, pos is its by-value argument), the found cell
// (0x685099..) and the origin after the table ran out (0x685035..).
for (const [a, off, at] of [[0x684d66, 0x10, 'origin'], [0x6850d4, 0x28, 'found'], [0x68506c, 0x1c, 'not found']]) {
  Interceptor.attach(ptr(a), function () {
    const p = this.context.esp.add(off);
    emit({ ev: 'deliver', req: this.context.esi.toString(), pos: f3(p), at });
  });
}
send({ record_finder: true });
