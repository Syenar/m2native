// Record loot chests, resurrections and parties (docs/gameplay.md §4.3.5,
// §6.16, §6.20). Load once a mission is in GameStateLevel. Only reads
// memory.
//
// Writes <tmp>/m2oracle-<pid>-heroes.jsonl, one object per line; rng is
// the synced randomizer [state, counter]; floats are raw u32 bits:
//   {ev:"consts", shares:[armour, weapon, elixir, potion, artefact], gold,
//        a1, a2}       m2RandomChest*Possibility, m2ChestRandomGold,
//                      m2RandomChestArmour1/2Possibility
//   {ev:"pick", now, unit, name, rng0, rng1, branch:{fn, rng0, rng1, ok},
//        gold, items}  RandomizerLootPickUpStrategy::PickUp 0x414dc0 with
//                      the item function it called (0x414b00 armour,
//                      0x414330 weapon, 0x414050 elixir, 0x413d50 potion,
//                      0x414880 artefact), the GiveMoney 0x718280 amount
//                      made inside it and the AddItem 0x6483c0 count
//   {ev:"open", now, lp}    LootPickup::Open 0x725f70
//   {ev:"pickup", now, lp, unit}  LootPickup::PickUp 0x726250
//   {ev:"res", now, args, ret, rng0}  GraveManager::Resurrect 0x5a5e40
//   {ev:"casting_end", now, b, ok}    PartsBuilder 0x4f70a0
//   {ev:"shuffle", now, n, before, after, rng0, rng1}  0x5b6fe0
//   {ev:"speed", now, fx, on}   party SpeedFactor apply 0x4eaf00 (on) /
//                               remove 0x4eaf30
'use strict';
const MAX = 200000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-heroes.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o || 0).readU32();
const hex = (p) => p.toString();
const now = () => at(0x87d090).readPointer().readU32();
const rngObj = () => at(0x87d0d0).readPointer().readPointer();
const rng = () => { const r = rngObj(); return [r.readU32(), r.add(4).readU32()]; };
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const tid = () => Process.getCurrentThreadId();

emit({
  ev: 'consts',
  shares: [0xa0eef4, 0xa0efb4, 0xa0f074, 0xa0f0a4, 0xa0f0d4].map((a) => u32(at(a))),
  gold: u32(at(0xa0ee28)),
  a1: u32(at(0xa0ef24)),
  a2: u32(at(0xa0ef54)),
});

// The pick in progress on each thread (nested calls are matched by it, not
// by return address: see README).
const pick = {};
Interceptor.attach(at(0x414dc0), {
  onEnter(a) {
    const unit = a[0];
    this.rec = { ev: 'pick', now: now(), unit: hex(unit), name: nameOf(unit), rng0: rng(), branch: null, gold: null, items: 0 };
    pick[tid()] = this.rec;
  },
  onLeave() {
    const r = this.rec; delete pick[tid()];
    r.rng1 = rng();
    emit(r);
  },
});
const BRANCH = { 0x414b00: 'armour', 0x414330: 'weapon', 0x414050: 'elixir', 0x413d50: 'potion', 0x414880: 'artefact' };
for (const a of Object.keys(BRANCH)) {
  Interceptor.attach(at(Number(a)), {
    onEnter() { this.p = pick[tid()]; if (this.p) this.b = { fn: BRANCH[a], rng0: rng() }; },
    onLeave(ret) { if (this.p) { this.b.rng1 = rng(); this.b.ok = ret.toUInt32() & 0xff; this.p.branch = this.b; } },
  });
}
// GiveMoney (thiscall, float on the stack).
Interceptor.attach(at(0x718280), function () {
  const p = pick[tid()]; if (!p) return;
  p.gold = u32(this.context.esp, 4);
});
Interceptor.attach(at(0x6483c0), function () {
  const p = pick[tid()]; if (p) p.items++;
});
Interceptor.attach(at(0x725f70), function () {
  emit({ ev: 'open', now: now(), lp: hex(this.context.ecx) });
});
Interceptor.attach(at(0x726250), function (a) {
  emit({ ev: 'pickup', now: now(), lp: hex(this.context.ecx), unit: hex(a[0]), name: nameOf(a[0]) });
});
Interceptor.attach(at(0x5a5e40), {
  onEnter(a) { this.rec = { ev: 'res', now: now(), ecx: hex(this.context.ecx), args: [0, 1, 2].map((i) => a[i].toUInt32()), rng0: rng() }; },
  onLeave(ret) { this.rec.ret = ret.toUInt32() & 0xff; emit(this.rec); },
});
Interceptor.attach(at(0x4f70a0), function (a) {
  emit({ ev: 'casting_end', now: now(), b: hex(this.context.ecx), ok: a[0].toUInt32() & 0xff });
});
Interceptor.attach(at(0x5b6fe0), {
  onEnter(a) {
    this.b = a[0]; this.e = a[1];
    const cnt = this.e.sub(this.b).toInt32() >> 2;
    this.n = cnt;
    this.rec = { ev: 'shuffle', now: now(), n: cnt, before: Array.from({ length: Math.min(cnt, 64) }, (_, i) => u32(this.b, 4 * i)), rng0: rng() };
  },
  onLeave() {
    this.rec.after = Array.from({ length: Math.min(this.n, 64) }, (_, i) => u32(this.b, 4 * i));
    this.rec.rng1 = rng();
    emit(this.rec);
  },
});
Interceptor.attach(at(0x4eaf00), function () { emit({ ev: 'speed', now: now(), fx: hex(this.context.ecx), on: 1 }); });
Interceptor.attach(at(0x4eaf30), function () { emit({ ev: 'speed', now: now(), fx: hex(this.context.ecx), on: 0 }); });
