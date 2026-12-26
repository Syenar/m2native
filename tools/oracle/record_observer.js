// Record the order buildings join the building observer (scene ext
// 0xacad98, list +0x38..+0x3c; docs/gaps.md "Randomizer": RandomizeALL's
// moves walk this list, and the port uses id order). Load before the
// mission starts (after background.js). Only reads memory.
//
// Hooks (REA exe-decomp):
//   0x547850  the Building extender's join: sends event 0x6ad106, which the
//             observer's handler 0x538a80 turns into a push_back when the
//             entity is not in the list yet (0x4199d0).
//   scene.dll eSpawn::DoSpawn exports: every entity spawned, in order.
// Each line: {ev:"join"|"spawn", n (running index), t (game ms), e, name,
//   id (object id u16 +0xa8), pos [x, y]} and, for the first 4 joins, a
//   backtrace of Majesty2.exe return addresses.
// Writes <tmp>/m2oracle-<pid>-observer.jsonl.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-observer.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const exe = Process.getModuleByName('Majesty2.exe');
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const inExe = (p) => p.compare(exe.base) >= 0 && p.compare(exe.base.add(exe.size)) < 0;
const owner = new NativeFunction(ptr(0x87df0c).readPointer(), 'pointer', ['pointer'], 'thiscall');
const info = (e) => {
  try { return { e: e.toString(), name: nameOf(e), id: e.add(0xa8).readU16(), pos: [e.add(0x54).readFloat(), e.add(0x58).readFloat()] }; } catch (x) { return { e: e.toString() }; }
};
let joins = 0, spawns = 0;
Interceptor.attach(ptr(0x547850), {
  onEnter() {
    const o = Object.assign({ ev: 'join', n: joins, t: now() }, info(owner(this.context.ecx)));
    if (joins < 4) { try { o.bt = Thread.backtrace(this.context, Backtracer.ACCURATE).filter(inExe).slice(0, 10).map((p) => p.toString()); } catch (x) {} }
    joins++;
    log(o);
  },
});
for (const x of scn.enumerateExports().filter((x) => x.type === 'function' && x.name.indexOf('?DoSpawn@eSpawn@xEntity@@') >= 0)) {
  Interceptor.attach(x.address, { onLeave(r) { if (!r.isNull()) log(Object.assign({ ev: 'spawn', n: spawns++, t: now() }, info(r))); } });
}
send({ record_observer: true });
