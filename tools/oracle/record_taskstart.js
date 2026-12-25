// Hero task starts and ends, motive counts and lair spawns (12_trade_posts
// comparison, docs/gaps.md row 83). Load in GameStateLevel, before
// unpause.js. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-taskstart.jsonl:
//   {ev:"set", t, e, name, task, id, pos, bt}
//       TaskManager::SetCurrentTask 0x427d00 for a task whose owner
//       (task +0x28) is a hero; id = the task's name literal (vt+0x10);
//       bt = return addresses (fuzzy backtrace, 6 frames) to tell Think
//       (0x4e6b90 / 0x4e6c80) from the reactions (OnNotify 0x4b6980)
//   {ev:"stop", t, e, name, task, id, status}
//       Task::Stop 0x426a60 of an active hero task; status = +0x38 before
//       the reset (Process result: 1 working, else finished)
//   {ev:"count", t, m, owner, name, before, after}   Motivator Count 0x4f1320
//   {ev:"force", t, m, owner, name, before, after}   Motivator Force 0x4f1380
//       before/after = [current motive, counter work, counter relaxation]
//   {ev:"spawn", t, e, name, pos}    eSpawn::DoSpawn of beast_* / logovo_*
//   {ev:"gone", t, e, name}          a tracked beast no longer reads as one
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-taskstart.jsonl', 'w');
let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const at = (a) => ptr(a);
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const r2 = (v) => Math.round(v * 100) / 100;
const pos = (e) => { try { return [r2(e.add(0x54).readFloat()), r2(e.add(0x58).readFloat())]; } catch (x) { return null; } };
const ids = {};
function taskId(task) {
  try {
    const f = task.readPointer().add(0x10).readPointer();
    const k = f.toString();
    if (k in ids) return ids[k];
    let id = null;
    if (f.readU8() === 0xb8 && f.add(5).readU8() === 0xc3) id = ptr(f.add(1).readU32()).readCString();
    ids[k] = id;
    return id;
  } catch (e) { return null; }
}
const owner = (task) => { try { return task.add(0x28).readPointer(); } catch (e) { return ptr(0); } };
const isHero = (nm) => nm !== null && nm.indexOf('hero_') === 0;
Interceptor.attach(at(0x427d00), function () {
  const task = this.context.esp.add(4).readPointer();
  const e = owner(task);
  const nm = nameOf(e);
  if (!isHero(nm)) return;
  let bt = [];
  try { bt = Thread.backtrace(this.context, Backtracer.FUZZY).slice(0, 6).map((a) => a.toString()); } catch (x) { /* none */ }
  log({ ev: 'set', t: now(), e: e.toString(), name: nm, task: task.toString(), id: taskId(task), pos: pos(e), bt });
});
Interceptor.attach(at(0x426a60), function () {
  const task = this.context.ecx;
  try { if (task.add(0x34).readU8() === 0) return; } catch (x) { return; }
  const e = owner(task);
  const nm = nameOf(e);
  if (!isHero(nm)) return;
  log({ ev: 'stop', t: now(), e: e.toString(), name: nm, task: task.toString(), id: taskId(task), status: task.add(0x38).readU32() });
});
const mstate = (m) => [m.add(0x18).readU32(), m.add(0x28).readU32(), m.add(0x2c).readU32()];
function mowner(m) {
  for (const off of [0x14, 4, 8]) {
    try { const e = m.add(off).readPointer(); const nm = nameOf(e); if (nm && /^[a-z]/i.test(nm)) return [e.toString(), nm]; } catch (x) { /* next */ }
  }
  return [null, null];
}
for (const [addr, ev] of [[0x4f1320, 'count'], [0x4f1380, 'force']]) {
  Interceptor.attach(at(addr), {
    onEnter() { this.m = this.context.ecx; this.b = mstate(this.m); this.t = now(); },
    onLeave() { const [o, nm] = mowner(this.m); log({ ev, t: this.t, m: this.m.toString(), owner: o, name: nm, before: this.b, after: mstate(this.m) }); },
  });
}
const tracked = new Map();
for (const x of scn.enumerateExports().filter((x) => x.type === 'function' && x.name.indexOf('?DoSpawn@eSpawn@xEntity@@') >= 0)) {
  Interceptor.attach(x.address, {
    onLeave(r) {
      const nm = nameOf(r);
      if (!nm || !/^(beast_|logovo_)/.test(nm)) return;
      log({ ev: 'spawn', t: now(), e: r.toString(), name: nm, pos: pos(r) });
      if (nm.indexOf('beast_') === 0) tracked.set(r.toString(), nm);
    },
  });
}
setInterval(() => {
  for (const [k, nm] of tracked) {
    if (nameOf(ptr(k)) !== nm) { tracked.delete(k); log({ ev: 'gone', t: now(), e: k, name: nm }); }
  }
}, 2000);
