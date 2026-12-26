// Record the town's units (single_02/single_03 sieges): once a second, for
// every peasant, guard, taxer and caravan, the behaviour's current task and its
// sub-task (RTTI), the Unit extender's inside-building fields and health;
// every notification 0x45..0x5c (attacks) they get, with the sender. Same
// hooks as record_ogre.js (Behaviour::OnNotify 0x4b6980 to find the
// behaviours, eQuantControl::NextQuant for the clock). Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-town.jsonl:
//   {ev:"q", t, e, name, pos, task, sub, in:[u20,u21,u24], sm, hp} (sm = Behaviour +0x34 safety mode)
//   {ev:"notify", t, e, id, from, fromName, fromPos}
//   {ev:"track", t, e, name, b}
'use strict';
const MATCH = /^(peasant_male|peasant_female|guard_veteran|taxer|caravan)$/;
// Health extender (index at 0xa0f118, health +0x1c, as exec.js reads it).
function hpOf(e) {
  try {
    const t = e.add(0xa0).readPointer(); if (t.isNull()) return null;
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer(), i = ptr(0xa0f118).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return null;
    const h = b.add(4 * i).readPointer(); return h.isNull() ? null : h.add(0x1c).readFloat();
  } catch (x) { return null; }
}
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-town.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);

const at = (va) => ptr(va); // not relocated
const sc = Process.getModuleByName('scene.dll');
let qc = null;
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const v3 = (p) => [p.readFloat(), p.add(4).readFloat(), p.add(8).readFloat()];
function cls(obj) {
  try {
    if (obj.isNull()) return null;
    const vt = obj.readPointer();
    const col = vt.sub(4).readPointer();
    const td = col.add(0xc).readPointer();
    return td.add(8).readCString().replace(/^\.\?AV/, '').replace(/@@$/, '');
  } catch (e) { return '?'; }
}
// Unit extender (0x415590): entity +0xa0 -> +0x14 vector, index *0xa0ec30, minus 8.
function unitExt(e) {
  try {
    const idx = at(0xa0ec30).readU32();
    const t = e.add(0xa0).readPointer();
    if (t.isNull()) return null;
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
    if (b.isNull() || idx >= end.sub(b).toInt32() >> 2) return null;
    const x = b.add(idx * 4).readPointer();
    return x.isNull() ? null : x.sub(8);
  } catch (e) { return null; }
}

const tracked = new Map(); // owner -> behaviour
Interceptor.attach(at(0x4b6980), {
  onEnter(args) {
    const b = this.context.ecx;
    let o;
    try { o = b.add(0x14).readPointer(); } catch (e) { return; }
    const key = o.toString();
    if (!tracked.has(key)) {
      const n = nameOf(o);
      if (!n || !MATCH.test(n)) return;
      tracked.set(key, b);
      log({ ev: 'track', t: now(), e: key, name: n, b: b.toString() });
    }
    const nt = args[0];
    const id = nt.add(4).readU32() & 0x7fffffff;
    if (id < 0x45 || id > 0x5c) return;
    const rec = { ev: 'notify', t: now(), e: key, id };
    try {
      const p = nt.add(8).readPointer();
      if (!p.isNull() && id >= 0x45 && id <= 0x5c) { rec.from = p.toString(); rec.fromName = nameOf(p); rec.fromPos = v3(p.add(0x54)); }
    } catch (e) { }
    log(rec);
  },
});
for (const [va, kind] of [[0x4c7c30, 'go_safety'], [0x4c8050, 'waypoint'], [0x4c7f20, 'protect']]) {
  Interceptor.attach(at(va), { onEnter(args) {
    try { const e = args[0]; log({ ev: 'order', t: now(), kind, e: e.toString(), name: nameOf(e), pos: v3(e.add(0x54)) }); } catch (x) { log({ ev: 'order', t: now(), kind }); }
  } });
}
let lastT = -1;
Interceptor.attach(sc.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() {
  qc = this.context.ecx;
  const t = now();
  if (t === lastT || Math.floor(t / 1000) === Math.floor(lastT / 1000)) return;
  lastT = t;
  for (const [key, b] of tracked) {
    try {
      const o = ptr(key);
      const task = b.add(0x1c).readPointer();
      const name = nameOf(o);
      if (!name || !MATCH.test(name) || !b.add(0x14).readPointer().equals(o)) { tracked.delete(key); log({ ev: 'untrack', t, e: key }); continue; }
      const rec = { ev: 'q', t, e: key, name, pos: v3(o.add(0x54)), task: cls(task), sm: b.add(0x34).readU8(), hp: hpOf(o) };
      if (!task.isNull()) {
        rec.sub = cls(task.add(4).readPointer());
        if (rec.task && rec.task.indexOf('Waypoint') >= 0) rec.wp = [task.add(0x468).readU32(), task.add(0x46c).readU8(), task.add(0x46d).readU8()];
      }
      const u = unitExt(o);
      if (u) rec.in = [u.add(0x20).readU8(), u.add(0x21).readU8(), u.add(0x24).readU32()];
      log(rec);
    } catch (e) { }
  }
} });
send({ town: 'recording' });
