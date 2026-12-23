// Record the pather's per-area passage cost in scene.dll (docs/gameplay.md
// "Entity areas" and section 8.6): xPather::PassageCost(eHandle, eArea)
// 0x100ee9f0 and the sum over the met areas 0x100eeb30, to check
// m2_game::passage::{area_cost, areas_cost}. Load once a mission is in
// GameStateLevel. Only reads memory; scene.dll is relocated, so every
// address is module base + (VA - 0x10000000).
//
// Writes <tmp>/m2oracle-<pid>-areas.jsonl, one object per line; floats are
// raw u32 bits:
//   {ev:"consts", blocked, oob, half}  scene 0x10126564 / 0x1011e730 / 0x101aed3c
//   {ev:"area", k, me, owner, ob, f9, ign, mp:[3], op:[3], mpl, opl, unit,
//    blk, cost, up, stat, coll, rel, fl, x}
//       one per 0x100ee9f0 call: k = sequence number; me / owner = 1 when
//       present (0 when null), ob = obstacle id (area+0x18), f9 / ign =
//       handle+9 / +0xa, positions and players (+0x54.., +0xb0), unit =
//       owner +0xb7 bit 0, blk = profile blockers (+0xc), cost = profile
//       cost for ob (null out of range); what the helpers answered when they
//       ran: up = Uplink(owner) is the walker (0x100eea2e), stat =
//       Stationary (0x100eea48), coll = collider test (0x100eeaac), rel =
//       relation (0x100eead0), fl = obstacle flags (0x100eeae8); x = the
//       exit: 0 = zero, 1 = BLOCKED, 2 = the profile cost
//   {ev:"sum", n, ks:[k...], acc:[bits...], blocked}
//       one per 0x100eeb30 call: the area records in call order (last area
//       first), the rounded running sum after each (0x100eeb79)
//
// With WALKER_ONLY (on when <tmp>/m2oracle-<pid>-areas-walker exists),
// only calls with a walker entity (handle +0 set, e.g. the trajectory
// builder's IsPassable 0x10104250) are written: a sum with its area
// records when one of them had a walker, and walker calls made outside a
// sum.
'use strict';
const MAX = 150000;
const scn = Process.getModuleByName('scene.dll');
const s = (va) => scn.base.add(va - 0x10000000);
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
let WALKER_ONLY = false;
try { File.readAllText(dir + '/m2oracle-' + Process.id + '-areas-walker'); WALKER_ONLY = true; } catch (e) {}
const out = new File(dir + '/m2oracle-' + Process.id + '-areas.jsonl', 'w');
let n = 0, buf = [], done = false;
const listeners = [];
const emit = (o) => {
  if (done) return;
  if (n++ >= MAX) { done = true; for (const l of listeners) l.detach(); return; }
  buf.push(JSON.stringify(o));
};
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const pos = (e) => [u(e.add(0x54)), u(e.add(0x58)), u(e.add(0x5c))];
const hook = (va, f) => listeners.push(Interceptor.attach(s(va), f));
emit({ ev: 'consts', blocked: u(s(0x10126564)), oob: u(s(0x1011e730)), half: u(s(0x101aed3c)) });

let k = 0;
const cur = {}; // per thread: the area record in progress
const sums = {}; // per thread: the sum in progress
hook(0x100ee9f0, function () {
  const sp = this.context.esp;
  const h = sp.add(4).readPointer(), area = sp.add(8).readPointer();
  const me = h.readPointer(), owner = area.add(8).readPointer(), prof = h.add(4).readPointer();
  const ob = area.add(0x18).readU8();
  const r = { ev: 'area', k: k++, me: me.isNull() ? 0 : 1, owner: owner.isNull() ? 0 : 1, same: !me.isNull() && me.equals(owner) ? 1 : 0, ob, f9: h.add(9).readU8(), ign: h.add(0xa).readU16() };
  if (!me.isNull()) { r.mp = pos(me); r.mpl = me.add(0xb0).readU8(); }
  if (!owner.isNull()) { r.op = pos(owner); r.opl = owner.add(0xb0).readU8(); r.unit = owner.add(0xb7).readU8() & 1; }
  if (!prof.isNull()) {
    r.blk = prof.add(0xc).readU16();
    const b = prof.add(0x54).readPointer();
    const cnt = b.isNull() ? 0 : prof.add(0x58).readPointer().sub(b).toInt32() >> 2;
    r.cost = ob < cnt ? u(b.add(ob * 4)) : null;
  }
  r.me_ptr = me; // kept for the uplink test, dropped before emitting
  cur[this.threadId] = r;
  const sm = sums[this.threadId];
  if (sm) sm.ks.push(r.k);
});
const field = (name, get) => function () { const r = cur[this.threadId]; if (r) r[name] = get(this.context, r); };
hook(0x100eea2e, field('up', (c, r) => (c.eax.equals(r.me_ptr) ? 1 : 0)));
hook(0x100eea48, field('stat', (c) => c.eax.toUInt32() & 0xff));
hook(0x100eeaac, field('coll', (c) => c.eax.toUInt32() & 0xff));
hook(0x100eead0, field('rel', (c) => c.eax.toInt32()));
hook(0x100eeae8, field('fl', (c) => c.eax.add(0x1c).readU16()));
const exit = (x) => function () {
  const r = cur[this.threadId]; if (!r) return; delete cur[this.threadId]; r.x = x; delete r.me_ptr;
  const sm = sums[this.threadId];
  if (sm && WALKER_ONLY) { sm.areas.push(r); if (r.me) sm.walker = true; return; }
  if (!WALKER_ONLY || r.me) emit(r);
};
hook(0x100eea07, exit(0));
hook(0x100eeb08, exit(1));
hook(0x100eeb13, exit(2));

hook(0x100eeb30, function () {
  const v = this.context.esp.add(8).readPointer();
  const b = v.add(4).readPointer();
  const cnt = b.isNull() ? 0 : v.add(8).readPointer().sub(b).toInt32() >> 2;
  sums[this.threadId] = { ev: 'sum', n: cnt, ks: [], acc: [], blocked: 0, areas: [], walker: false };
});
hook(0x100eeb7d, function () { const sm = sums[this.threadId]; if (sm) sm.acc.push(u(this.context.esp.add(0xc))); });
const endSum = (blocked) => function () {
  const sm = sums[this.threadId]; if (!sm) return; delete sums[this.threadId]; sm.blocked = blocked;
  const areas = sm.areas, walker = sm.walker; delete sm.areas; delete sm.walker;
  if (WALKER_ONLY && !walker) return;
  for (const r of areas) emit(r);
  emit(sm);
};
hook(0x100eeb98, endSum(1));
hook(0x100eeb93, endSum(0));
hook(0x100eebb5, endSum(0));
send({ record_areas: true });
