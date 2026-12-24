// Record emotions and the unit-action effects of a running mission
// (docs/gameplay.md 4.3.5 "Execute" and "Effect types", 4.3.11
// EmotionsManager). Load in GameStateLevel after unpause.js; spawn heroes
// with exec.js (warriors for taunt, mages and blademasters for AoE,
// priests for mass heals, dark priests for summons, `exp hero_ N` to reach
// their minimum levels) and enemies to fight. Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-actions.jsonl (floats as numbers):
//   {ev:"emo", t, e, n, tag, ret, cur0, prev0, time0, cur, prev, time}
//       SetEmotion 0x4edc30(entity, tag): the caller's return address and
//       the EmotionsManager (+8 cur, +0xc prev, +0x10 time) before and
//       after; tags by name (null = the empty name)
//   {ev:"exec", t, owner, on, target, tn, st, aoe, loc, ranged, op, tp}
//       UnitAction::Execute 0x4a3820 (static +0x10 radius, +0x30 location,
//       +4 ranged); positions of owner and target
//   {ev:"hit", t, a, an, tg, tn, ap, tp, dmg, types, ret, ex}
//       Effects apply 0x4a8e30(hit): attacker +0xa4, target +0xac, damage
//       +0xb8, effect types (+0 count, entries of 0x14 from +4, type at
//       +0x10); ex = inside an Execute on this thread (else a missile)
//   {ev:"taunt", t, a, tg, ret}            0x4a8fe0
//   {ev:"summon", t, a, tg, ap, tp, k, pet, pn, pp, ret}  0x4a94e0 with
//       K (the default direction at [0x87d1b4])
//   {ev:"knock", t, a, tg, ap, tp, force, ret, r0}   0x4a9060 (r0 = the
//       synced generator before), force passed to 0x70a9c0
//   {ev:"kpos", t, e, p}   the thrown entity's position every quant until
//   {ev:"kend", t, e, p}   0x70b100 ends the flight
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-actions.jsonl', 'w');
const at = (a) => ptr(a);
const hex = (p) => p.toString();
let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const now = () => at(0x87d090).readPointer().readU32();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const f = (p) => +p.readFloat().toFixed(4);
const pos = (e) => { try { return e.isNull() ? null : [f(e.add(0x54)), f(e.add(0x58)), f(e.add(0x5c))]; } catch (x) { return null; } };
// A tag (eName): refcounted entry with its string at +0xc.
const tagName = (t) => { try { return t.isNull() ? null : stdString(t.add(0xc)); } catch (e) { return null; } };

// The EmotionsManager of an entity: entity +0xa4 property table (+8..+0xc),
// index at 0xac504c, sentinel 0xac505c.
function emo(e) {
  try {
    const t = e.add(0xa4).readPointer();
    const b = t.add(8).readPointer(), end = t.add(0xc).readPointer();
    const i = at(0xac504c).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return null;
    const m = b.add(4 * i).readPointer();
    if (m.isNull() || m.equals(at(0xac505c))) return null;
    return m;
  } catch (x) { return null; }
}
const state = (m) => (m ? { cur: tagName(m.add(8).readPointer()), prev: tagName(m.add(0xc).readPointer()), time: f(m.add(0x10)) } : null);

Interceptor.attach(at(0x4edc30), {
  onEnter(a) {
    const e = this.context.esp.add(4).readPointer(), tag = this.context.esp.add(8).readPointer();
    const m = emo(e);
    const s = state(m);
    this.r = { ev: 'emo', t: now(), e: hex(e), n: nameOf(e), tag: tagName(tag), ret: hex(this.returnAddress), cur0: s && s.cur, prev0: s && s.prev, time0: s && s.time };
    this.m = m;
  },
  onLeave() {
    const s = state(this.m);
    if (s) { this.r.cur = s.cur; this.r.prev = s.prev; this.r.time = s.time; }
    log(this.r);
  },
});

const inExec = {};
Interceptor.attach(at(0x4a3820), {
  onEnter(a) {
    inExec[this.threadId] = (inExec[this.threadId] || 0) + 1;
    try {
      const act = this.context.ecx, st = act.add(0x28).readPointer();
      const owner = a[0], target = a[1];
      log({ ev: 'exec', t: now(), owner: hex(owner), on: nameOf(owner), target: hex(target), tn: nameOf(target), st: hex(st),
        aoe: f(st.add(0x10)), loc: st.add(0x30).readU32(), ranged: st.add(4).readU8(), op: pos(owner), tp: pos(target) });
    } catch (e) { /* */ }
  },
  onLeave() { inExec[this.threadId]--; },
});

function types(hit) {
  const r = [];
  try { const c = hit.readU32(); for (let i = 0; i < c && i < 8; i++) r.push(hit.add(4 + 0x14 * i + 0x10).readU32()); } catch (e) { /* */ }
  return r;
}
Interceptor.attach(at(0x4a8e30), {
  onEnter() {
    const hit = this.context.esp.add(4).readPointer();
    const a = hit.add(0xa4).readPointer(), tg = hit.add(0xac).readPointer();
    this.r = { ev: 'hit', t: now(), a: hex(a), an: nameOf(a), tg: hex(tg), tn: nameOf(tg), ap: pos(a), tp: pos(tg), dmg: f(hit.add(0xb8)), types: types(hit), ex: (inExec[this.threadId] || 0) > 0 };
  },
  onLeave(r) { this.r.ret = r.toUInt32() & 0xff; log(this.r); },
});
Interceptor.attach(at(0x4a8fe0), {
  onEnter() { const hit = this.context.esp.add(8).readPointer(); this.r = { ev: 'taunt', t: now(), a: nameOf(hit.add(0xa4).readPointer()), tg: nameOf(hit.add(0xac).readPointer()) }; },
  onLeave(r) { this.r.ret = r.toUInt32() & 0xff; log(this.r); },
});
Interceptor.attach(at(0x4a94e0), {
  onEnter() {
    const hit = this.context.esp.add(8).readPointer();
    this.list = this.context.esp.add(12).readPointer();
    const a = hit.add(0xa4).readPointer(), tg = hit.add(0xac).readPointer();
    let k = null;
    try { const kp = at(0x87d1b4).readPointer(); k = [f(kp), f(kp.add(4)), f(kp.add(8))]; } catch (e) { /* */ }
    this.r = { ev: 'summon', t: now(), a: nameOf(a), tg: nameOf(tg), ap: pos(a), tp: pos(tg), k, n0: this.list.readU32() };
  },
  onLeave(r) {
    this.r.ret = r.toUInt32() & 0xff;
    try {
      const c = this.list.readU32();
      if (c > this.r.n0) { const pet = this.list.add(4 * c).readPointer(); this.r.pet = hex(pet); this.r.pn = nameOf(pet); this.r.pp = pos(pet); }
    } catch (e) { /* */ }
    log(this.r);
  },
});
const thrown = new Map();
Interceptor.attach(at(0x4a9060), {
  onEnter() {
    const hit = this.context.esp.add(8).readPointer();
    const a = hit.add(0xa4).readPointer(), tg = hit.add(0xac).readPointer();
    let r0 = null;
    try { r0 = at(0x87d0d0).readPointer().readPointer().readU32(); } catch (e) { /* */ }
    this.r = { ev: 'knock', t: now(), a: nameOf(a), tg: hex(tg), tn: nameOf(tg), ap: pos(a), tp: pos(tg), r0 };
    this.tg = tg;
  },
  onLeave(r) {
    this.r.ret = r.toUInt32() & 0xff;
    log(this.r);
    if (this.r.ret) thrown.set(hex(this.tg), { e: this.tg, t0: this.r.t });
  },
});
Interceptor.attach(at(0x70a9c0), {
  onEnter() {
    const v = this.context.esp.add(4).readPointer();
    try { log({ ev: 'force', t: now(), v: [f(v), f(v.add(4)), f(v.add(8))] }); } catch (e) { /* */ }
  },
});
Interceptor.attach(at(0x70b100), {
  onEnter() {
    // ecx: the knockback extender; its owner is found among the thrown.
    log({ ev: 'kend', t: now(), ext: hex(this.context.ecx), thrown: [...thrown].map(([k, v]) => ({ e: k, p: pos(v.e) })) });
  },
});
const scn = Process.getModuleByName('scene.dll');
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), {
  onEnter() {
    if (!thrown.size) return;
    const t = now();
    for (const [k, v] of thrown) {
      if (t - v.t0 > 8000) { thrown.delete(k); continue; }
      log({ ev: 'kpos', t, e: k, p: pos(v.e) });
    }
  },
});
