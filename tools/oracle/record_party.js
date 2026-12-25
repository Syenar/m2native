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
//   {ev:"gold", t, op, k, kind, v, m0, m1, ret, ctx}
//       Kingdom::Add 0x6563a0 (op "add", v = f32 delta) and Kingdom::Set
//       0x656320 (op "set", v = new value): ECX kingdom k, [esp+4] kind,
//       [esp+8] f32; money +4 before (m0) and after (m1); ret = return
//       address (the caller's call site, mapped to its procedure with REA
//       afterwards: the keeper calls are mostly virtual, vt+0x10); ctx = the
//       context hooks below active on this thread, innermost last
//   {ev:"treasury", t, k, m}    every kingdom seen by Add/Set, every 5 s
//   {ev:"pay", t, p0, p1, c, r0, r1, ok, ret, ctx}
//       Keeper Pay 0x4b1280 (thiscall on the payer keeper; [esp+4] cost
//       keeper, [esp+8] receiver keeper or null): money +4 of the payer
//       before / after (p0, p1), of the cost (c) and of the receiver
//       before / after (r0, r1, null without one): the kingdom's payments
//       (hire, research, placement, upgrade, resurrection); hero purchases
//       do not pass here (run s2-28620)
//   {ev:"buy", t, hero, bld, type, tag, ok}
//       Purchaser order 0x4fb9a0 (hero, building, commodity type, commodity
//       tag): one per item a hero orders
// Context hooks (source of a treasury change, by the function on the
// stack): bot steps build 0x673e00, research 0x673120, resurrect 0x672de0,
// hire 0x673c10, upgrade 0x6732f0, flag 0x674970, spell 0x6745c0, party
// 0x673550 / 0x673440, bot placer callback 0x4a0b30; party approve 0x5b4300;
// daily income TreasuresGenerator::Pay 0x724c00; duty put_card 0x4319f0;
// tax get_to_card 0x431a30; Unit::GiveMoney 0x718280 (caravans: tax card).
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

const ctxStack = {};
const CTX = [
  [0x673e00, 'bot_build'], [0x673120, 'bot_research'], [0x672de0, 'bot_resurrect'], [0x673c10, 'bot_hire'],
  [0x6732f0, 'bot_upgrade'], [0x674970, 'bot_flag'], [0x6745c0, 'bot_spell'], [0x673550, 'bot_party'],
  [0x673440, 'bot_party_start'], [0x4a0b30, 'bot_place_cb'], [0x5b4300, 'party_approve'],
  [0x724c00, 'day_income'], [0x4319f0, 'duty_put'], [0x431a30, 'tax_get'], [0x718280, 'unit_give_money'],
];
for (const [a, name] of CTX) {
  Interceptor.attach(at(a), {
    onEnter() { const id = Process.getCurrentThreadId(); (ctxStack[id] = ctxStack[id] || []).push(name); this.id = id; },
    onLeave() { const s = ctxStack[this.id]; if (s) s.pop(); },
  });
}
const kingdoms = {};
function goldHook(a, op) {
  Interceptor.attach(at(a), {
    onEnter() {
      const sp = this.context.esp;
      this.k = this.context.ecx;
      kingdoms[this.k.toString()] = this.k;
      this.rec = { ev: 'gold', t: now(), op, k: this.k.toString(), kind: sp.add(4).readU32(), v: sp.add(8).readFloat(),
        m0: this.k.add(4).readFloat(), ret: '0x' + this.returnAddress.toString(16),
        ctx: (ctxStack[Process.getCurrentThreadId()] || []).slice() };
    },
    onLeave() { try { this.rec.m1 = this.k.add(4).readFloat(); } catch (x) { /* skip */ } log(this.rec); },
  });
}
Interceptor.attach(at(0x4b1280), {
  onEnter() {
    const sp = this.context.esp;
    this.p = this.context.ecx;
    this.r = sp.add(8).readPointer();
    const m = (q) => { try { return q.isNull() ? null : q.add(4).readFloat(); } catch (x) { return null; } };
    this.m = m;
    this.rec = { ev: 'pay', t: now(), p0: m(this.p), c: m(sp.add(4).readPointer()), r0: m(this.r),
      ret: '0x' + this.returnAddress.toString(16), ctx: (ctxStack[Process.getCurrentThreadId()] || []).slice() };
  },
  onLeave(ret) { const r = this.rec; r.ok = ret.toInt32() & 0xff; r.p1 = this.m(this.p); r.r1 = this.m(this.r); log(r); },
});
Interceptor.attach(at(0x4fb9a0), {
  onEnter() {
    const sp = this.context.esp;
    this.rec = { ev: 'buy', t: now(), hero: sp.add(4).readPointer().toString(), bld: sp.add(8).readPointer().toString(), type: sp.add(12).readU32() };
    try { const q = sp.add(16).readPointer().add(0xc); this.rec.tag = (q.add(0x18).readU32() >= 16 ? q.add(4).readPointer() : q.add(4)).readCString(); } catch (x) { /* skip */ }
  },
  onLeave(ret) { this.rec.ok = ret.toInt32() & 0xff; log(this.rec); },
});
goldHook(0x6563a0, 'add');
goldHook(0x656320, 'set');
let lastSample = -1;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), {
  onLeave() {
    const t = now();
    if (t < 0 || (lastSample >= 0 && t - lastSample < 5000)) return;
    lastSample = t;
    for (const key in kingdoms) { try { log({ ev: 'treasury', t, k: key, m: kingdoms[key].add(4).readFloat() }); } catch (x) { /* skip */ } }
  },
});
