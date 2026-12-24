// Record missiles in flight (docs/render/game-fx.md "Missiles"): every
// Missile quant 0x7234d0 (ecx = the Missile extender) before and after the
// move, with the game clock. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-missiles.jsonl, one object per quant:
//   {t, m, pos0:[x,y,z], pos1:[x,y,z], start:[...], aim:[...], v, mode, slope, k}
// t = game ms (eQuantControl +0x40), m = the extender's address (one per
// missile), pos = the owner entity's +0x54 before and after (no pos1 when the
// quant deleted it: it arrived), start +0x18, aim +0x24 (re-taken from the
// target's chest_fx_point by 0x723420), velocity +0x1740, mode +0x1754
// (1 = ballistic), slope +0x30 and k +0x34 as 0x723420 left them.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-missiles.jsonl', 'w');
let buf = [];
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
let quants = null;
const nq = Process.getModuleByName('scene.dll').getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
Interceptor.attach(nq, { onEnter() { quants = this.context.ecx; } });
// xEntity::eExtender::Owner, the import 0x7234d0 calls through [0x87df0c].
const owner = new NativeFunction(ptr(0x87df0c).readPointer(), 'pointer', ['pointer'], 'thiscall');
const v3 = (p) => [p.readFloat(), p.add(4).readFloat(), p.add(8).readFloat()].map((x) => +x.toFixed(4));
Interceptor.attach(ptr(0x7234d0), {
  onEnter() {
    const m = this.context.ecx; this.m = m;
    try {
      this.o = owner(m);
      this.row = { t: quants ? quants.add(0x40).readU32() : -1, m: m.toString(), pos0: v3(this.o.add(0x54)), start: v3(m.add(0x18)), aim: v3(m.add(0x24)), v: m.add(0x1740).readFloat(), mode: m.add(0x1754).readS32() };
    } catch (e) { this.row = null; }
  },
  onLeave() {
    if (!this.row) return;
    try { this.row.pos1 = v3(this.o.add(0x54)); this.row.aim = v3(this.m.add(0x24)); this.row.slope = +this.m.add(0x30).readFloat().toFixed(5); this.row.k = +this.m.add(0x34).readFloat().toFixed(6); } catch (e) {}
    buf.push(JSON.stringify(this.row));
  },
});
send({ record_missiles: true, owner: owner.toString() });
