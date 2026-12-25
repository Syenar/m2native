// Parties on 12_trade_posts (docs/gaps.md rows 83 (e) and 94): where
// CastingTask's ProtectEntity puts the waiting heroes and what RandomFill
// finds around the tavern. Load in GameStateLevel with record_quests.js
// (closes the advisor boxes). Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-party.jsonl:
//   {ev:"ring", t, e, name, target, tname, tpos, inner, side, angle, point, me}
//       ProtectEntity next point 0x5177d0 (ecx = task; out point [esp+4]);
//       target = task +100 (its +0x54 position), owner = task +0x28
//   {ev:"cand", t, tavern, tpos, cands:[[e, name, d3]]}
//       RandomFill candidates 0x5b4da0(tavern) on leave: the static vector
//       0xacca88..0xacca8c of entity pointers, with 3-D distances to the
//       tavern's +0x54/+0x58/+0x5c
//   {ev:"fill", t, tavern}      RandomFill 0x5b5010 (ecx +8 = tavern)
//   {ev:"approve", t, a}        Approve 0x5b4300 (first argument)
//   {ev:"botstep", t}           Kingdom-Bot party step 0x673550
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-party.jsonl', 'w');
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
const pos3 = (e) => { try { return [r2(e.add(0x54).readFloat()), r2(e.add(0x58).readFloat()), r2(e.add(0x5c).readFloat())]; } catch (x) { return null; } };
Interceptor.attach(at(0x5177d0), {
  onEnter() { this.task = this.context.ecx; this.out = this.context.esp.add(4).readPointer(); },
  onLeave() {
    try {
      const task = this.task, e = task.add(0x28).readPointer(), tg = task.add(100).readPointer();
      log({ ev: 'ring', t: now(), e: e.toString(), name: nameOf(e), target: tg.toString(), tname: nameOf(tg), tpos: pos3(tg),
        inner: r2(task.add(0x5c).readFloat()), side: task.add(0x3c).readU32(), angle: task.add(0x40).readFloat(),
        point: [r2(this.out.readFloat()), r2(this.out.add(4).readFloat())], me: pos3(e) });
    } catch (x) { /* skip */ }
  },
});
Interceptor.attach(at(0x5b4da0), {
  onEnter() { this.tav = this.context.esp.add(4).readPointer(); this.t = now(); },
  onLeave() {
    try {
      const tp = pos3(this.tav), cands = [];
      const b = ptr(0xacca88).readPointer(), en = ptr(0xacca8c).readPointer();
      for (let p = b; p.compare(en) < 0 && cands.length < 64; p = p.add(4)) {
        const e = p.readPointer(), q = pos3(e);
        const d = q && tp ? r2(Math.hypot(q[0] - tp[0], q[1] - tp[1], q[2] - tp[2])) : null;
        cands.push([e.toString(), nameOf(e), d]);
      }
      log({ ev: 'cand', t: this.t, tavern: this.tav.toString(), tpos: tp, cands });
    } catch (x) { log({ ev: 'cand', t: this.t, err: String(x) }); }
  },
});
Interceptor.attach(at(0x5b5010), function () { try { log({ ev: 'fill', t: now(), tavern: this.context.ecx.add(8).readPointer().toString() }); } catch (x) { /* skip */ } });
Interceptor.attach(at(0x5b4300), function () { log({ ev: 'approve', t: now(), a: this.context.esp.add(4).readPointer().toString() }); });
Interceptor.attach(at(0x673550), function () { log({ ev: 'botstep', t: now() }); });
