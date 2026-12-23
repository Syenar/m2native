// Record combat, experience and levels once a map runs (load in GameStateLevel,
// after unpause.js; spawn fighters with exec.js).
//
// Lines of <tmp>/m2oracle-<pid>-combat3.jsonl (floats as raw u32 bits):
//   {ev:"hit", now, att, an, al, tgt, tn, tl, args:[6 raw], exp, dmg, raw, rng}
//       ComputeHit 0x4d2730 (cdecl): a[0] attacker, a[1] target entity,
//       result written to a[5] +0xb4 exp, +0xb8 damage, +0xbc raw damage;
//       an/tn def names (entity +0x84), al/tl Level +0x1c, ar/tr the
//       random stat blocks.
//   {ev:"apply", now, att, tgt, exp, dmg, hp0, hp1, max}   ApplyHit 0x4d2d80
//       (hit record a[0]: +0xa4 attacker, +0xac target), target Health
//       before and after.
//   {ev:"exp", now, o, n, lvl0, exp0, add, lvl1, exp1, max, lock}
//       AddExperience 0x56a460 (thiscall, ecx = Level extender).
//   {ev:"setmax", now, o, n, arg, cur0, max0, cur1, max1}  Health 0x56d5b0.
//   {ev:"hp", now, o, n, arg, force, cur0, cur1, min, max}  Health::SetValue
//       0x56d260 for unit owners (a[0] value, a[1] force).
//   {ev:"roll", now, o, n, base:[str,agi,int,sta], rng0, rng1, rnd}
//       the random stat roll 0x66c840(dst, base) at spawn (RPGModule notify 7
//       -> 0x66d5a0, heroes only): dst = RPGModule +0x104 (interface +0xec),
//       base = the RPG params row (*(RPGModule +0x100)); generator state and
//       counter before (rng0) and after (rng1), the rolled block (rnd).
// Hit records also carry ac/tc, the RPGModule's cache block (+0x30, inside
// its EffectorParams at +0x28; 14 floats: str agi int sta maxHealth maxMana
// movement dps[3] defence[3] frequencyFactor; items add to it), and as/ts,
// the second block of that EffectorParams (+0x98, same layout).
// Extender lookup: entity +0xa0 -> table +0x14..+0x18, index from the
// class's static (Level 0xa12a0c, Health 0xa0f118).
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-combat3.jsonl', 'w');
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o).readU32();
const hex = (p) => p.toString();
const now = () => at(0x87d090).readPointer().readU32();
const rngObj = () => at(0x87d0d0).readPointer().readPointer();
const rng = () => { const r = rngObj(); return [r.readU32(), r.add(4).readU32()]; };
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
function ext(e, idxAddr) {
  try {
    if (e.isNull()) return ptr(0);
    const t = e.add(0xa0).readPointer();
    if (t.isNull()) return ptr(0);
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
    const i = at(idxAddr).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
    return b.add(4 * i).readPointer();
  } catch (e2) { return ptr(0); }
}
const levelOf = (e) => { const l = ext(e, 0xa12a0c); return l.isNull() ? null : l.add(0x1c).readS32(); };
// RPGModule (index 0xa12ff0): its RPG interface is at +0x18; the random
// stat block (str, agi, int, sta) at interface +0xec..+0xf8.
const rndOf = (e) => { const r = ext(e, 0xa12ff0); return r.isNull() ? null : [0, 1, 2, 3].map((i) => u32(r, 0x18 + 0xec + 4 * i)); };
const block = (off) => (e) => { const r = ext(e, 0xa12ff0); return r.isNull() ? null : Array.from({ length: 14 }, (_, i) => u32(r, off + 4 * i)); };
const cacheOf = block(0x30), skillOf = block(0x98);
const healthOf = (e) => { const h = ext(e, 0xa0f118); return h.isNull() ? null : [u32(h, 0x1c), u32(h, 0x24)]; };
let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);

Interceptor.attach(at(0x4d2730), {
  onEnter(a) {
    try {
      this.args = [0, 1, 2, 3, 4, 5].map((i) => a[i].toUInt32());
      this.out = a[5];
      const att = a[0], tgt = a[1];
      this.rec = { ev: 'hit', now: now(), att: hex(att), an: nameOf(att), al: levelOf(att), tgt: hex(tgt), tn: nameOf(tgt), tl: levelOf(tgt), ar: rndOf(att), tr: rndOf(tgt), ac: cacheOf(att), tc: cacheOf(tgt), as: skillOf(att), ts: skillOf(tgt), args: this.args, rng: rng() };
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { const o = this.out; this.rec.exp = u32(o, 0xb4); this.rec.dmg = u32(o, 0xb8); this.rec.raw = u32(o, 0xbc); } catch (e) {}
    log(this.rec);
  },
});
Interceptor.attach(at(0x4d2d80), {
  onEnter(a) {
    try {
      const h = a[0];
      this.tgt = h.add(0xac).readPointer();
      this.rec = { ev: 'apply', now: now(), att: hex(h.add(0xa4).readPointer()), tgt: hex(this.tgt), exp: u32(h, 0xb4), dmg: u32(h, 0xb8), hp0: healthOf(this.tgt) };
    } catch (e) { this.rec = null; }
  },
  onLeave(r) {
    if (!this.rec) return;
    this.rec.ret = r.toUInt32() & 0xff;
    this.rec.hp1 = healthOf(this.tgt);
    log(this.rec);
  },
});
Interceptor.attach(at(0x56a460), {
  onEnter(a) {
    try {
      const l = this.context.ecx, o = l.add(0x14).readPointer();
      this.l = l;
      this.rec = { ev: 'exp', now: now(), o: hex(o), n: nameOf(o), lvl0: l.add(0x1c).readS32(), exp0: u32(l, 0x24), add: a[0].toUInt32(), max: l.add(0x18).readS32(), lock: l.add(0x1c4).readU8() };
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { this.rec.lvl1 = this.l.add(0x1c).readS32(); this.rec.exp1 = u32(this.l, 0x24); } catch (e) {}
    log(this.rec);
  },
});
Interceptor.attach(at(0x56d5b0), {
  onEnter(a) {
    try {
      const h = this.context.ecx, o = h.add(0x14).readPointer();
      this.h = h;
      this.rec = { ev: 'setmax', now: now(), o: hex(o), n: nameOf(o), arg: a[0].toUInt32(), cur0: u32(h, 0x1c), max0: u32(h, 0x24) };
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { this.rec.cur1 = u32(this.h, 0x1c); this.rec.max1 = u32(this.h, 0x24); } catch (e) {}
    log(this.rec);
  },
});
Interceptor.attach(at(0x56d260), {
  onEnter(a) {
    try {
      const h = this.context.ecx, o = h.add(0x14).readPointer();
      this.h = h;
      this.rec = { ev: 'hp', now: now(), o: hex(o), n: nameOf(o), arg: a[0].toUInt32(), force: a[1].toUInt32() & 0xff, cur0: u32(h, 0x1c), min: u32(h, 0x20), max: u32(h, 0x24) };
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { this.rec.cur1 = u32(this.h, 0x1c); } catch (e) {}
    log(this.rec);
  },
});
Interceptor.attach(at(0x66c840), {
  onEnter(a) {
    try {
      const dst = a[0], base = a[1], o = dst.sub(0x104).add(0x14).readPointer();
      this.dst = dst;
      this.rec = { ev: 'roll', now: now(), o: hex(o), n: nameOf(o), base: [0, 1, 2, 3].map((i) => u32(base, 4 * i)), rng0: rng() };
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { this.rec.rng1 = rng(); this.rec.rnd = [0, 1, 2, 3].map((i) => u32(this.dst, 4 * i)); } catch (e) {}
    log(this.rec);
  },
});
