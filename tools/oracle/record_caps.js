// Record what makes the HUD's tax counters (COUNTER_taxer_cap,
// COUNTER_building_cap on ENTITY_CARD/PANEL_taxing) push their captions into
// the kingdom (gaps row 112). Static reading [O, REA]: the counter's
// property-batch virtual 0x7b4250 and SetIndex 0x7b41a0 call 0x7b3d40, which
// on a value/caption mismatch calls 0x7b3820, which fires the listener
// 0x5d9430 (atof of the caption -> ChangeMin{Duty,Collect}MoneyUserAction).
// Logs, for the two cap counters only (name at counter+4, as 0x5d9430
// compares it), each of those calls with a 24-frame backtrace, plus the
// cut-scene GUI hide 0x551630 and FinishCSS 0x551fc0 and the entity-card
// refresh 0x5d9540, so the first sync can be placed. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-caps.jsonl:
//   {ev:"batch"|"sync"|"fire"|"setindex", t, c, name, bt}
//   {ev:"listener", t, name, caption, bt}
//   {ev:"css_hide"|"css_finish"|"card_refresh", t, bt}
'use strict';
const MAX = 20000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-caps.jsonl', 'a');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const at = (a) => ptr(a);
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.ACCURATE).slice(0, 24).map((p) => p.toString()); } catch (e) { return null; } };
const capName = (c) => { const s = stdString(c.add(4)); return s && s.indexOf('_cap') >= 0 ? s : null; };

for (const [a, ev] of [[0x7b4250, 'batch'], [0x7b3d40, 'sync'], [0x7b3820, 'fire'], [0x7b41a0, 'setindex']]) {
  Interceptor.attach(at(a), { onEnter() {
    const c = this.context.ecx, name = capName(c);
    if (!name) return;
    emit({ ev, t: now(), c: c.toString(), name, bt: bt(this.context) });
  } });
}
Interceptor.attach(at(0x5d9430), { onEnter(args) {
  emit({ ev: 'listener', t: now(), name: stdString(args[1].add(4)), caption: stdString(args[0]), bt: bt(this.context) });
} });
const seen = {};
for (const [a, ev] of [[0x551630, 'css_hide'], [0x551fc0, 'css_finish'], [0x5d9540, 'card_refresh']]) {
  Interceptor.attach(at(a), { onEnter() {
    seen[ev] = (seen[ev] || 0) + 1;
    if (seen[ev] > 200) return;
    emit({ ev, t: now(), bt: (bt(this.context) || []).slice(0, 8) });
  } });
}
send({ caps: 'recording' });
