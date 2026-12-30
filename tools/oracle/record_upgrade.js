// Record why a building upgrade is refused (docs/gaps.md row 110, run 70):
// entry/exit hooks only (mid-function hooks crashed r53). Only reads memory.
//
// [O, REA decompile-all]: GotoNextUpgrade 0x53bcf0 (thiscall on the
// Upgrades extender) raises +0x208 when 0x53bc70(0) answers 0; 0x53bc70
// answers 1 when +0x208 reached the count 0x53bb40 (+0x210 cap, else the
// mission's max_up_level - 1, else the slot count +0x20), 5 when +0x20c
// is set and 0x542f10 fails, else 0x53b180's answer (2, 3 kingdom flag /
// prerequisites, 4 a 0x6ad115 handler's veto). MakeUpgradeAction's apply
// 0x635bd0 skips 0x53bcf0 while the Building extender (index [0xa0ebec])
// has +0x74 set.
//
// Lines of <tmp>/m2oracle-<pid>-upgrade.jsonl:
//   {ev:"check", ret, lvl:+0x208, flag:+0x20c, cap:+0x210, slots:+0x20, count}
//       0x53bc70 (count = 0x53bb40's answer, hooked too)
//   {ev:"goto", ret}                 0x53bcf0
//   {ev:"apply", id, building74}     0x635bd0 on entry (the action's id +4)
'use strict';
const DIR = Process.getTmpDir();
const out = new File(DIR + '/m2oracle-' + Process.id + '-upgrade.jsonl', 'w');
const log = (o) => { out.write(JSON.stringify(o) + '\n'); out.flush(); };
const attach = (va, h) => { try { Interceptor.attach(ptr(va), h); } catch (e) { log({ ev: 'hookfail', va: va.toString(16), err: String(e) }); } };
function ext(e, idxAddr) {
  const t = e.add(0xa0).readPointer();
  if (t.isNull()) return ptr(0);
  const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
  const i = ptr(idxAddr).readU32();
  if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
  return b.add(4 * i).readPointer();
}
// The building by object id (+0xa8), from the scene building list (SE
// 0xacad98, +0x38..+0x3c, as exec.js walks it).
// SE_Get through the exe's import slot, as exec.js.
const seGet = new NativeFunction(ptr(0x87d79c).readPointer(), 'pointer', ['pointer'], 'mscdecl');
function findEnt(id) {
  const bl = seGet(ptr(0xacad98));
  for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
    const e = p.readPointer(); if (!e.isNull() && e.add(0xa8).readU16() === id) return e;
  }
  return ptr(0);
}
let count = null;
attach(0x53bb40, { onLeave(rv) { count = rv.toInt32(); } });
attach(0x53bc70, {
  onEnter() { this.u = this.context.ecx; count = null; },
  onLeave(rv) {
    const u = this.u; const o = { ev: 'check', ret: rv.toInt32() };
    try { o.lvl = u.add(0x208).readS32(); o.flag = u.add(0x20c).readU8(); o.cap = u.add(0x210).readS32(); o.slots = u.add(0x20).readS32(); } catch (e) { o.err = String(e); }
    o.count = count; log(o);
  },
});
attach(0x53bcf0, { onLeave(rv) { log({ ev: 'goto', ret: rv.toInt32() & 0xff }); } });
attach(0x635bd0, {
  onEnter() {
    const o = { ev: 'apply' };
    try {
      o.id = this.context.ecx.add(4).readU16();
      const e = findEnt(o.id);
      if (!e.isNull()) { const b = ext(e, 0xa0ebec); o.building74 = b.isNull() ? null : b.add(0x74).readU8(); }
    } catch (e) { o.err = String(e); }
    log(o);
  },
});
send({ upgrade: 'recording' });
