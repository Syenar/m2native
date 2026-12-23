// Record hero and tower abilities in a running mission (docs/gameplay.md
// 5.3, 5.5, 5.6 and 4.3.5): guard tower targets, heals and buffs, thefts and
// every unit action executed with the caster's mana. Load in GameStateLevel
// after unpause.js; spawn heroes with exec.js (for example
// `m2SpawnCrowd "hero_priest" "player" 3`, `"hero_rogue"`, the Kingdom Bot
// `m2KingdomAI 1` for towers). Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-abilities.jsonl (floats as raw u32 bits,
// pointers hex strings; run 7140 wrote `alive` as `dead` and `valive` as
// `vdead`):
//   {ev:"enemies", t, task, owner, on, list:[{e,n,hp,max,alive}]}
//       StationaryAttack gather 0x51fd90 (from 0x51f790): the owner's
//       sensor enemy list (+0x6c..+0x70) in order, before the filter
//   {ev:"start", t, kind, task, owner, on, target, tn, mode, thp, tmax}
//       the attacker hand-over 0x52bf90(target, mode) inside an OnStart:
//       kind "tower" (0x51f760), "heal" (0x509850), "buff" (0x50e6e0)
//   {ev:"fellows", t, kind, owner, on, list:[{e,n,hp,max,alive}]}
//       at the heal / buff OnStart: the owner's fellow list (+0x9c..+0xa0)
//   {ev:"exec", t, owner, on, target, tn, st, mana_cost, cd, type, f24,
//    align, aoe, mana0, mana1, thp0, thp1}  (run 7140 wrote +0x24 as type)   UnitAction::Execute 0x4a3820
//   {ev:"steal", t, thief, thn, victim, vn, valive, give:[amount..], ret}
//       the steal 0x4d2fd0 with the GiveMoney 0x718280 amounts inside it
//   {ev:"theft_offer", t, task, owner, on, target, tn, ret}   0x520910
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-abilities.jsonl', 'w');
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o).readU32();
const hex = (p) => p.toString();
let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const now = () => at(0x87d090).readPointer().readU32();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
// Extender of entity `e` whose index the game keeps at `idx` (the static
// written by the accessor's first call: 0x43a5d0 Death, 0x4d34f0 sensor,
// 0x48af90 Mana, the Health accessor).
function ext(e, idx) {
  try {
    if (e.isNull()) return ptr(0);
    const t = e.add(0xa0).readPointer();
    if (t.isNull()) return ptr(0);
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
    const i = at(idx).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
    return b.add(4 * i).readPointer();
  } catch (e2) { return ptr(0); }
}
const HEALTH = 0xa0f118, DEATH = 0xa0f780, SENSOR = 0xac0588, MANA = 0xa13158;
const hp = (e) => { const h = ext(e, HEALTH); return h.isNull() ? null : u32(h, 0x1c); };
const maxHp = (e) => { const h = ext(e, HEALTH); return h.isNull() ? null : u32(h, 0x24); };
// Death extender +0x18: 1 while alive (0x43b6e0).
const alive = (e) => { const d = ext(e, DEATH); return d.isNull() ? null : d.add(0x18).readU8(); };
const mana = (e) => { const m = ext(e, MANA); return m.isNull() ? null : u32(m, 0x1c); };
// 0x415590 +0x20: inside a building.
function list(b, end, f) {
  const a = [];
  try { for (let p = b; p.compare(end) < 0 && a.length < 200; p = p.add(4)) a.push(f(p.readPointer())); } catch (e) { /* */ }
  return a;
}
const brief = (e) => ({ e: hex(e), n: nameOf(e), hp: hp(e), max: maxHp(e), alive: alive(e) });

// StationaryAttack CollectCandidates 0x51f790 -> 0x51fd90(out, begin, end, pred).
const inGather = {};
Interceptor.attach(at(0x51f790), {
  onEnter() { inGather[this.threadId] = this.context.ecx; },
  onLeave() { delete inGather[this.threadId]; },
});
Interceptor.attach(at(0x51fd90), {
  onEnter(a) {
    const task = inGather[this.threadId];
    if (!task) return;
    const owner = task.add(0x28).readPointer();
    log({ ev: 'enemies', t: now(), task: hex(task), owner: hex(owner), on: nameOf(owner), list: list(a[1], a[2], brief) });
  },
});

// OnStart -> 0x52bf90(target, mode).
const inStart = {};
const starts = [[0x51f760, 'tower'], [0x509850, 'heal'], [0x50e6e0, 'buff']];
for (const [addr, kind] of starts) {
  Interceptor.attach(at(addr), {
    onEnter() {
      const task = this.context.ecx;
      inStart[this.threadId] = { kind, task };
      if (kind === 'tower') return;
      const owner = task.add(0x28).readPointer();
      const s = ext(owner, SENSOR);
      if (!s.isNull()) log({ ev: 'fellows', t: now(), kind, owner: hex(owner), on: nameOf(owner), list: list(s.add(0x9c).readPointer(), s.add(0xa0).readPointer(), brief) });
    },
    onLeave() { delete inStart[this.threadId]; },
  });
}
Interceptor.attach(at(0x52bf90), {
  onEnter(a) {
    const s = inStart[this.threadId];
    if (!s) return;
    const owner = s.task.add(0x28).readPointer(), target = a[0];
    log({ ev: 'start', t: now(), kind: s.kind, task: hex(s.task), owner: hex(owner), on: nameOf(owner), target: hex(target), tn: nameOf(target), mode: a[1].toUInt32(), thp: hp(target), tmax: maxHp(target) });
  },
});

// UnitAction::Execute 0x4a3820(owner, target, ..): ecx = the action, its
// static data at +0x28 (+8 mana cost, +0xc cooldown, +0x10 AoE radius,
// +0x1c alignment, +0x20 type: the hit test index of 0x4a2960).
Interceptor.attach(at(0x4a3820), {
  onEnter(a) {
    this.r = null;
    try {
      const act = this.context.ecx, st = act.add(0x28).readPointer();
      const owner = a[0], target = a[1];
      this.owner = owner; this.target = target;
      this.r = { ev: 'exec', t: now(), owner: hex(owner), on: nameOf(owner), target: hex(target), tn: nameOf(target), st: hex(st),
        mana_cost: u32(st, 8), cd: u32(st, 0xc), aoe: u32(st, 0x10), align: u32(st, 0x1c), type: u32(st, 0x20), f24: u32(st, 0x24),
        mana0: mana(owner), thp0: target.isNull() ? null : hp(target) };
    } catch (e) { this.r = null; }
  },
  onLeave(r) {
    if (!this.r) return;
    this.r.ret = r.toUInt32() & 0xff;
    this.r.mana1 = mana(this.owner);
    this.r.thp1 = this.target.isNull() ? null : hp(this.target);
    log(this.r);
  },
});

// The steal 0x4d2fd0(thief, victim) and the GiveMoney calls inside it.
const stealing = {};
Interceptor.attach(at(0x4d2fd0), {
  onEnter() {
    const thief = this.context.esp.add(4).readPointer(), victim = this.context.esp.add(8).readPointer();
    stealing[this.threadId] = this.r = { ev: 'steal', t: now(), thief: hex(thief), thn: nameOf(thief), victim: hex(victim), vn: nameOf(victim), valive: alive(victim), give: [] };
  },
  onLeave(r) { this.r.ret = r.toUInt32(); delete stealing[this.threadId]; log(this.r); },
});
Interceptor.attach(at(0x718280), function () {
  const s = stealing[this.threadId];
  if (s) s.give.push(this.context.esp.add(4).readU32());
});
Interceptor.attach(at(0x520910), {
  onEnter() {
    const task = this.context.ecx;
    this.r = { ev: 'theft_offer', t: now(), task: hex(task), owner: hex(task.add(0x28).readPointer()), on: nameOf(task.add(0x28).readPointer()) };
  },
  onLeave(r) { this.r.ret = r.toUInt32(); log(this.r); },
});
