// Record when mission triggers fire (docs/missions.md section 2), to diff a
// mission's script timeline against the port's (`M2_TRACE_TRIGGERS`). Load
// in GameStateLevel, before unpause.js. Only reads memory.
//
// scene.dll exports [O, REA pseudo-code of scene.dll]:
//   eTriggers::Quant 0x100d7850 (this = the extender's eTriggers sub-object):
//     the trigger pointers are the vector [this-0xc, this-0x8), in mission
//     file order; each gets eTrigger::Quant.
//   eTrigger::On(bool) 0x100d4bb0: +4 condition, +8 action list, +0xc flags
//     (bit 0 on, bit 1 disabled, bit 2 autoreset); turning on runs the
//     action list (vt+0xc), turning off resets the condition (vt+0x10).
//
// Writes <tmp>/m2oracle-<pid>-triggers.jsonl:
//   {ev:"list", t, n}                 the trigger vector, once and on change
//   {ev:"on", t, i, on, flags}        a state change of trigger i (index in
//                                     the vector, -1 if not in it)
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-triggers.jsonl', 'w');
const emit = (o) => { out.write(JSON.stringify(o) + '\n'); out.flush(); };
const scn = Process.getModuleByName('scene.dll');
const exp = (n) => scn.getExportByName(n);
// eQuantControl +0x40 is the game time in ms, taken from the last
// NextQuant (as record_quests.js does).
let qc = null;
Interceptor.attach(exp('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
let index = new Map(), lastKey = '';
Interceptor.attach(exp('?Quant@eTriggers@xHelper@@UAEXXZ'), { onEnter() {
  const t = this.context.ecx; const b = t.sub(0xc).readPointer(), e = t.sub(8).readPointer();
  const n = e.sub(b).toInt32() >> 2; const key = b + ':' + n;
  if (key === lastKey) return;
  lastKey = key; index = new Map();
  for (let i = 0; i < n; i++) index.set(b.add(4 * i).readPointer().toString(), i);
  emit({ ev: 'list', t: now(), n });
} });
Interceptor.attach(exp('?On@eTrigger@xHelper@@QAEX_N@Z'), {
  onEnter(a) { this.tr = this.context.ecx; this.f0 = this.tr.add(0xc).readU32(); },
  onLeave() {
    const f1 = this.tr.add(0xc).readU32();
    if ((f1 & 1) === (this.f0 & 1)) return;
    const i = index.has(this.tr.toString()) ? index.get(this.tr.toString()) : -1;
    emit({ ev: 'on', t: now(), i, on: f1 & 1, flags: f1 });
  },
});
send({ triggers: 'recording' });
