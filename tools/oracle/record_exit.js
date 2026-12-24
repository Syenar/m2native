// Record the peasants' and taxers' safety-stay exit conditions: every call
// of PeasantExit 0x4e4cf0, PeasantBreak 0x4e4dd0 and TaxerExit 0x4e39f0
// (polled by GoSafetyBuildingMovement::IsDone 0x514450 every 2.5 s while
// the behaviour is not in safety mode) with the unit, its position and
// the result; and GoSafetyBuildingMovement::IsDone's result. Only reads
// memory. Load with record_town.js.
//
// Writes <tmp>/m2oracle-<pid>-exit.jsonl:
//   {ev:"cond", t, f, e, name, pos, r}
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-exit.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const sc = Process.getModuleByName('scene.dll');
let qc = null;
const now = () => (qc ? qc.add(0x40).readU32() : -1);
Interceptor.attach(sc.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const v2 = (p) => [p.readFloat(), p.add(4).readFloat()];
for (const [va, f] of [[0x4e4cf0, 'PeasantExit'], [0x4e4dd0, 'PeasantBreak'], [0x4e39f0, 'TaxerExit']]) {
  Interceptor.attach(ptr(va), {
    onEnter(args) { this.e = args[0]; },
    onLeave(r) {
      try { log({ ev: 'cond', t: now(), f, e: this.e.toString(), name: nameOf(this.e), pos: v2(this.e.add(0x54)), r: r.toInt32() & 0xff }); } catch (x) { }
    },
  });
}
send({ exit: 'recording' });
