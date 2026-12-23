// Record hero hiring: order payment, production progress, the hire
// completion and the spawn placement (docs/gameplay.md 6.18, 7.2.3 and
// 8.4.3). Load once a mission is in GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-hire.jsonl, one object per line; floats are
// raw u32 bits; a keeper is {vt, m, w, pr}:
//   {ev:"order", ty, payer, price, payer1, acc, acc1}
//       EntitySeller order making 0x582b90 (commodity type [esp+8]): the
//       Pay 0x4b13d0 inside (payer keeper = ecx, price = [esp+4]) and the
//       seller account AddAll 0x4b1380 inside (absent for units)
//   {ev:"trade", vt5, time, dt, p0, p1}
//       TradeOrder progress 0x44b000 with a commodity (+4): vt5 = the
//       commodity's time getter (vtable +0x14), time = Commodity +0xa4,
//       dt = eQuantImpl::delta, p0 / p1 = progress +0x1c before and after
//   {ev:"hire", seller, sname, cost, time, pop, unit, uname}
//       RecruitHeroOrderCallback 0x5862a0(commodity): seller = callback +8,
//       cost = commodity Cost keeper (+0x5c), time = +0xa4, pop = +0x13c,
//       the spawned unit (the entity 0x421ac0 placed)
//   {ev:"place", ret, ent, name, pos, org, rng0, rng1, step, p0, occ, spos, sdir}
//       placement 0x421ac0(entity, pos, origin): step / p0 = the push-out
//       step and start (0x421a40 edi / esi), occ = the answers of the
//       occupancy test 0x421570 in order, spos / sdir = the SetPlacement
//       arguments
'use strict';
const MAX = 100000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-hire.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const hex = (p) => '0x' + p.toString(16);
const v3 = (p) => [u(p), u(p.add(4)), u(p.add(8))];
const tid = () => Process.getCurrentThreadId();
const inRange = (a, lo, hi) => { const x = a.toUInt32(); return x >= lo && x <= hi; };
const keeper = (p) => p.isNull() ? null : { vt: u(p), m: u(p.add(4)), w: u(p.add(0xc)), pr: p.add(0x14).readU16() };
const stdString = (s) => (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const rng = () => { const r = ptr(0x87d0d0).readPointer().readPointer(); return [u(r), u(r.add(4))]; };

const ord = {};
Interceptor.attach(ptr(0x582b90), {
  onEnter() { this.rec = { ev: 'order', ty: this.context.esp.add(8).readS32() }; ord[tid()] = this.rec; },
  onLeave() {
    delete ord[tid()];
    const r = this.rec;
    if (r.pp) { r.payer1 = keeper(r.pp); delete r.pp; }
    if (r.ap) { r.acc1 = keeper(r.ap); delete r.ap; }
    emit(r);
  },
});
Interceptor.attach(ptr(0x4b13d0), function () {
  // The first Pay / AddAll inside 0x582b90 (0x582b90 calls each once
  // directly; return addresses are not used, Frida misreports them when
  // other scripts hook the same entry).
  const r = ord[tid()]; if (!r || r.pp) return;
  r.pp = this.context.ecx; r.payer = keeper(r.pp); r.price = keeper(this.context.esp.add(4).readPointer());
});
Interceptor.attach(ptr(0x4b1380), function () {
  const r = ord[tid()]; if (!r || r.ap) return;
  r.ap = this.context.ecx; r.acc = keeper(r.ap); r.added = keeper(this.context.esp.add(4).readPointer());
});

Interceptor.attach(ptr(0x44b000), {
  onEnter() {
    const o = this.context.ecx; this.o = o;
    const c = o.add(4).readPointer();
    if (c.isNull()) return;
    this.rec = { ev: 'trade', vt5: hex(c.readPointer().add(0x14).readPointer()), time: u(c.add(0xa4)), dt: u(delta), p0: u(o.add(0x1c)) };
  },
  onLeave() { if (this.rec) { this.rec.p1 = u(this.o.add(0x1c)); emit(this.rec); } },
});

const hire = {};
Interceptor.attach(ptr(0x5862a0), {
  onEnter() {
    const cb = this.context.ecx, c = this.context.esp.add(4).readPointer();
    const seller = cb.add(8).readPointer();
    this.rec = { ev: 'hire', seller: hex(seller), sname: nameOf(seller), cost: keeper(c.add(0x5c)), time: u(c.add(0xa4)), pop: c.add(0x13c).readU8() };
    hire[tid()] = this.rec;
  },
  onLeave() { delete hire[tid()]; emit(this.rec); },
});
const place = {};
Interceptor.attach(ptr(0x421ac0), {
  onEnter() {
    const sp = this.context.esp, e = sp.add(4).readPointer();
    this.rec = { ev: 'place', ret: hex(this.returnAddress), ent: hex(e), name: nameOf(e), pos: v3(sp.add(8).readPointer()), org: v3(sp.add(0xc).readPointer()), rng0: rng(), occ: [] };
    place[tid()] = this.rec;
    const h = hire[tid()];
    if (h && inRange(this.returnAddress, 0x5862a0, 0x586574)) { h.unit = hex(e); h.uname = this.rec.name; }
  },
  onLeave() { delete place[tid()]; this.rec.rng1 = rng(); emit(this.rec); },
});
Interceptor.attach(ptr(0x421a40), function () {
  // Only 0x421ac0 calls it (at 0x421c73); Frida's return address is not
  // reliable for this entry (push ecx), so the placement in progress is used.
  const r = place[tid()]; if (!r) return;
  r.step = v3(this.context.edi); r.p0 = v3(this.context.esi);
});
Interceptor.attach(ptr(0x421570), {
  onEnter() { this.r = place[tid()] && inRange(this.returnAddress, 0x421a40, 0x421ab3) ? place[tid()] : null; },
  onLeave(ret) { if (this.r) this.r.occ.push(ret.toUInt32() & 0xff); },
});
// The SetPlacement(pos, dir) call at 0x421c85 (`call [0x87df84]`, 6 bytes):
// [esp] = pos, [esp+4] = dir.
Interceptor.attach(ptr(0x421c85), function () {
  const r = place[tid()]; if (!r) return;
  r.spos = v3(this.context.esp.readPointer()); r.sdir = v3(this.context.esp.add(4).readPointer());
});
send({ record_hire: true });
