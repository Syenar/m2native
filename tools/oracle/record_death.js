// Record UnitDeath phases (docs/render/game-fx.md "Entity opacity"): every
// UnitDeath quant 0x553e90 (ecx = the extender). Only reads memory.
// Writes <tmp>/m2oracle-<pid>-death.jsonl: one object whenever an
// extender's phase (+0x1c) or fade flag (+0x44) changes, and its last quant
// (the entity is deleted inside the quant that takes the opacity under 0.1):
//   {t, d, name, phase, fade, timer, a48, a4c}
// t = game ms (eQuantControl +0x40), d = the extender, name = the owner's
// def name, timer = +0x40 (a game-ms deadline, 0 = none), a48 / a4c = the
// phase progress floats.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-death.jsonl', 'w');
let buf = [];
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
let quants = null;
Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { quants = this.context.ecx; } });
const owner = new NativeFunction(ptr(0x87df0c).readPointer(), 'pointer', ['pointer'], 'thiscall');
const stdString = (s) => { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; } };
const last = new Map();
Interceptor.attach(ptr(0x553e90), {
  onEnter() {
    const d = this.context.ecx;
    try {
      const row = { t: quants ? quants.add(0x40).readU32() : -1, d: d.toString(), phase: d.add(0x1c).readS32(), fade: d.add(0x44).readU32(), timer: d.add(0x40).readU32(), a48: +d.add(0x48).readFloat().toFixed(4), a4c: +d.add(0x4c).readFloat().toFixed(4) };
      const k = d.toString(), p = last.get(k);
      if (!p || p.phase !== row.phase || (p.fade !== 0) !== (row.fade !== 0)) { row.name = stdString(owner(d).add(0x84)); buf.push(JSON.stringify(row)); }
      last.set(k, row);
      this.k = k;
    } catch (e) {}
  },
});
// The quant that deletes the entity is the extender's last: flush the last
// row of every extender not seen for 2 s of game time.
setInterval(() => {
  const now = quants ? quants.add(0x40).readU32() : 0;
  for (const [k, r] of last) if (now - r.t > 2000) { r.lastSeen = true; buf.push(JSON.stringify(r)); last.delete(k); }
}, 500);
send({ record_death: true });
