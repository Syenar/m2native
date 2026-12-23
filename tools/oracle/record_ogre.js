// Record scripted units (single_01's ogre) quant by quant: position, the
// behaviour's current task and its sub-task, the WaypointBold task's
// current waypoint, the Unit extender's inside-building fields, and every
// notification the behaviour gets (docs/missions.md §8). Load in
// GameStateLevel together with record_quests.js and unpause.js. Only reads
// memory.
//
// Hooks (REA evidence in docs/missions.md §8):
//   Behaviour::OnNotify 0x4b6980 (ecx = Behaviour, arg = eNotify: +4 id,
//     +8 payload); owner = Behaviour +0x14; current task = +0x1c.
//   eQuantControl::NextQuant (scene.dll): one sample per quant.
//   Orders: go safety 0x4c7c30, waypoint 0x4c8050 (ecx = order params,
//     arg 0 = entity).
// Task classes come from MSVC RTTI (vtable[-1] -> COL +0xc -> type
// descriptor +8 name), so no game code is called.
//
// Writes <tmp>/m2oracle-<pid>-ogre.jsonl:
//   {ev:"q", t, e, name, pos:[x,y,z], task, sub, wp, in:[u20,u21], hp}
//   {ev:"notify", t, e, id, from, fromName, fromPos}
//   {ev:"order", t, kind, e, name, pos}
'use strict';
const MATCH = /ogre/i;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-ogre.jsonl', 'w');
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
    if (id === 9) return;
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
  if (t === lastT) return;
  lastT = t;
  for (const [key, b] of tracked) {
    try {
      const o = ptr(key);
      const task = b.add(0x1c).readPointer();
      const rec = { ev: 'q', t, e: key, pos: v3(o.add(0x54)), task: cls(task) };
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
send({ ogre: 'recording' });
