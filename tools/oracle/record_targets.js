// Record target allure (the scores Task::Evaluate stores for each candidate)
// with the inputs of the target managers' terms, the managers' parameters,
// and the gold of death prizes and attack-bounty payouts (docs/gameplay.md
// sections 5.2, 5.4.3, 7 and 8.3). Load once a mission is in
// GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-targets.jsonl, one object per line; floats
// are raw u32 bits, pointers hex strings:
//   {ev:"globals", hero:[10], monster:[4]}  the allure factor objects
//       0x9b5384 (+4..+0x28) and 0x9b5410 (+4..+0x10), whenever they change
//       (they load on first use)
//   {ev:"tm", tm, vt, ev3, owner, name, f:[...], rel}  once per manager;
//       ev3 = its Evaluate (vt[3]): hero 0x4c2580 f = +8..+0x28 (cl_dist ..
//       cl_research), rel = [loot, theft] relation counts; hero-monster
//       0x4c4130 f = +8..+0x14, rel = [relation count]; others f = +8..+0x14
//   {ev:"allure", tm, vt, id, owner, cand, cname, score, op:[x,y], cp:[x,y], t}
//       score = the f32 Task::Evaluate stored (0x427052); t (hero and
//       hero-monster managers) = what their terms saw: d = st(distance),
//       lvl / dng = level and st(danger), dt = st(danger_1*danger/level),
//       pc / plvl = st(prime cost) and level in the loot term, gold = the
//       theft term's has-gold test, lm / thm = [match, factor] per loot /
//       theft relation in map order
//       Flag quests add prize / cnt / div (the reward function's inputs,
//       prize as f32 bits) and R / statue (the reward and the statue
//       factor the flag term multiplies)
//   {ev:"addhero"|"removehero", order, hero}  Order::AddHero / RemoveHero
//   {ev:"payout0", flag, target, tname, orders:[prize bits...], total}
//       0x598556: the attack pool before the recipients are chosen
//   {ev:"payout", n, heroes, amount, sum}  0x5985c3 (sum = st(U + total))
//   {ev:"split", ret, total, heroes}  the split 0x597280
//   {ev:"take", unit, pct, tax, personal}  the dead unit's take 0x597000
//   {ev:"taken", unit_part}  the death prize 0x43a220 after the take
//   {ev:"give", unit, ret, split, amount, tax, personal, ok, tax_after,
//    personal_after}  every Unit::GiveMoney 0x718280'use strict';
const MAX = 300000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-targets.jsonl', 'w');
const at = (a) => ptr(a);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
const hex = (p) => p.toString();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);

// std::map<tag, f32> sizes: the maps' head pointers are at +0x30 / +0x3c (the
// terms read them), their sizes follow at +0x34 / +0x40.
const mapSize = (m) => { try { return m.readU32(); } catch (e) { return -1; } };
const seenTm = new Set();
let globalsKey = '';
function noteTm(tm) {
  const k = tm.toString();
  if (seenTm.has(k)) return;
  seenTm.add(k);
  const vt = u(tm), owner = tm.add(4).readPointer();
  const ev3 = ptr(vt).add(0xc).readU32();
  const rec = { ev: 'tm', tm: k, vt, ev3, owner: hex(owner), name: nameOf(owner) };
  // The hero manager (Evaluate = vt[3] = 0x4c2580) keeps cl_dist .. at +8.
  if (ev3 === 0x4c2580) { rec.f = us(tm.add(8), 9); rec.rel = [mapSize(tm.add(0x34)), mapSize(tm.add(0x40))]; }
  else { rec.f = us(tm.add(8), 4); if (ev3 === 0x4c4130) rec.rel = [mapSize(tm.add(0x18))]; }
  emit(rec);
}

// Per-thread record of the hero manager evaluation in progress.
const cur = {};
Interceptor.attach(at(0x4c2580), {
  onEnter(a) { cur[this.threadId] = { tm: this.context.ecx, t: {} }; },
  onLeave() { /* emitted at the store in Task::Evaluate */ },
});
const term = (tid) => cur[tid] && cur[tid].t;
// dist term 0x4c1de0: st(distance) stored at [esp+8] (0x4c1ded).
Interceptor.attach(at(0x4c1df1), function () { const t = term(this.threadId); if (t) t.d = u(this.context.esp.add(8)); });
// danger term 0x4c1d70: [esp+4] = level, [esp+0xc] = st(danger) at 0x4c1d94.
Interceptor.attach(at(0x4c1d94), function () {
  const t = term(this.threadId); if (!t) return;
  t.lvl = this.context.esp.add(4).readS32(); t.dng = u(this.context.esp.add(0xc));
});
Interceptor.attach(at(0x4c1da8), function () { const t = term(this.threadId); if (t) t.dt = u(this.context.esp.add(0xc)); });
// loot term 0x4c1bc0: st(prime cost) at [esp+0x10], esi = level (0x4c1be3).
Interceptor.attach(at(0x4c1be3), function () {
  const t = term(this.threadId); if (!t) return;
  t.pc = u(this.context.esp.add(0x10)); t.plvl = this.context.esi.toInt32();
});
// theft term 0x4c1c90: has-gold test result (al after the call, 0x4c1c9f).
Interceptor.attach(at(0x4c1c9f), function () { const t = term(this.threadId); if (t) t.gold = this.context.eax.toUInt32() & 0xff; });
// The relation chains: after each class test 0x571fe0 (loot 0x4c1c22, theft
// 0x4c1cfa), al = match, edi = the map pair (factor f32 at +4). Lists of
// [match, factor] in map order.
Interceptor.attach(at(0x4c1c22), function () { const t = term(this.threadId); if (t) (t.lm = t.lm || []).push([this.context.eax.toUInt32() & 0xff, u(this.context.edi.add(4))]); });
Interceptor.attach(at(0x4c1cfa), function () { const t = term(this.threadId); if (t) (t.thm = t.thm || []).push([this.context.eax.toUInt32() & 0xff, u(this.context.edi.add(4))]); });

// The flag reward functions (docs/gameplay.md 5.2): attack 0x4c4780 and
// protect 0x4c48b0 at `mov [esp+0x18], ebp` (0x4c4890 / 0x4c49c0): ebp =
// the divisor (min(L, max)+5) * min(count, 20), [esp+0x10] = st(trunc
// prize) (0 without an order), [esp+0xc] = count = heroes + 1, uncapped.
// Explore 0x4c4670 at `pop edi` 0x4c4734: ebx = divisor, [esp+0xc] =
// count; its prize only lives in ST0 there (the slot it came from holds
// the cap 20 by then), so it is read at 0x4c46ea, eax = trunc(prize).
const rewardAt = (a, explore) => Interceptor.attach(at(a), function () {
  const t = term(this.threadId); if (!t) return;
  const sp = this.context.esp;
  t.div = (explore ? this.context.ebx : this.context.ebp).toInt32();
  t.cnt = sp.add(0xc).readS32();
  if (!explore) t.prize = u(sp.add(0x10));
});
Interceptor.attach(at(0x4c46ea), function () {
  const t = term(this.threadId); if (!t) return;
  t.prize = Memory.alloc(4).writeFloat(this.context.eax.toInt32()).readU32();
});
rewardAt(0x4c4890, false);
rewardAt(0x4c49c0, false);
rewardAt(0x4c4734, true);
// The flag terms 0x4c1e10 / 0x4c2050 / 0x4c2290 after the reward call
// (0x4c2024 / 0x4c2264 / 0x4c24a4): [esp+0xc] = st(reward), [esp+0x1c] =
// the statue factor (1.0, or m2StatueAllure when the kingdom has one).
for (const a of [0x4c2024, 0x4c2264, 0x4c24a4]) {
  Interceptor.attach(at(a), function () {
    const t = term(this.threadId); if (!t) return;
    t.R = u(this.context.esp.add(0xc)); t.statue = u(this.context.esp.add(0x1c));
  });
}
// Order::AddHero 0x450900 / RemoveHero 0x4507c0 (ecx = order, [esp+4] =
// the hero): who runs which flag quest.
Interceptor.attach(at(0x450900), function () { const h = this.context.esp.add(4).readPointer(); emit({ ev: 'addhero', order: hex(this.context.ecx), hero: hex(h), name: nameOf(h) }); });
Interceptor.attach(at(0x4507c0), function () { const h = this.context.esp.add(4).readPointer(); emit({ ev: 'removehero', order: hex(this.context.ecx), hero: hex(h) }); });

// The hero-monster manager (vt[3] 0x4c4130; guards and hero hunters): its
// terms, into the same fields. loot 0x4c3f40 (pc at 0x4c3f63, chain after
// 0x571fe0 at 0x4c3f9a), danger 0x4c4010 (0x4c4034, 0x4c4048), dist
// 0x4c4080 (0x4c4091).
Interceptor.attach(at(0x4c4130), function () { cur[this.threadId] = { tm: this.context.ecx, t: {} }; });
Interceptor.attach(at(0x4c3f63), function () {
  const t = term(this.threadId); if (!t) return;
  t.pc = u(this.context.esp.add(0x10)); t.plvl = this.context.esi.toInt32();
});
Interceptor.attach(at(0x4c3f9a), function () { const t = term(this.threadId); if (t) (t.lm = t.lm || []).push([this.context.eax.toUInt32() & 0xff, u(this.context.edi.add(4))]); });
Interceptor.attach(at(0x4c4034), function () {
  const t = term(this.threadId); if (!t) return;
  t.lvl = this.context.esp.add(4).readS32(); t.dng = u(this.context.esp.add(0xc));
});
Interceptor.attach(at(0x4c4048), function () { const t = term(this.threadId); if (t) t.dt = u(this.context.esp.add(0xc)); });
Interceptor.attach(at(0x4c4091), function () { const t = term(this.threadId); if (t) t.d = u(this.context.esp.add(8)); });
// Task::Evaluate, right after `fstp [esp+0x1c]` (0x427052): [esp+0x14] =
// target manager, [esp+0x18] = task id (C string literal), [esp+0x1c] =
// st(score), [ebp] = candidate.
Interceptor.attach(at(0x427056), function () {
  const sp = this.context.esp;
  // The globals load on their first use (0x4c12f0 / 0x4c3a90): emit them
  // whenever they differ from the last emitted copy.
  const gh = us(at(0x9b5388), 10), gm = us(at(0x9b5414), 4), gk = gh.join() + ';' + gm.join();
  if (gk !== globalsKey) { globalsKey = gk; emit({ ev: 'globals', hero: gh, monster: gm }); }
  const tm = sp.add(0x14).readPointer();
  const idp = sp.add(0x18).readPointer();
  const cand = this.context.ebp.readPointer();
  const owner = tm.add(4).readPointer();
  noteTm(tm);
  const c = cur[this.threadId];
  const rec = {
    ev: 'allure', tm: hex(tm), vt: u(tm), id: idp.readCString(), owner: hex(owner), cand: hex(cand), cname: nameOf(cand),
    score: u(sp.add(0x1c)), op: owner.isNull() ? null : us(owner.add(0x54), 2), cp: cand.isNull() ? null : us(cand.add(0x54), 2),
  };
  if (c && c.tm.equals(tm)) rec.t = c.t;
  delete cur[this.threadId];
  emit(rec);
});

// OrderFlag death payout (0x5984e0..): edi = flag object; the attack orders
// at [edi+0x28]..[edi+0x2c] (0x38 each, prize f32 at +0x24).
Interceptor.attach(at(0x598556), function () {
  const sp = this.context.esp, flag = this.context.edi;
  const target = sp.readPointer();
  const orders = [];
  try {
    for (let p = flag.add(0x28).readPointer(), e = flag.add(0x2c).readPointer(); !p.isNull() && p.compare(e) < 0; p = p.add(0x38)) orders.push(u(p.add(0x24)));
  } catch (x) {}
  emit({ ev: 'payout0', flag: hex(flag), target: hex(target), tname: nameOf(target), orders, total: u(sp.add(0x1c)) });
});
let splitting = 0;
const recips = (vec) => { const a = []; try { for (let p = vec.add(4).readPointer(), e = vec.add(8).readPointer(); !p.isNull() && p.compare(e) < 0; p = p.add(4)) a.push(hex(p.readPointer())); } catch (x) {} return a; };
Interceptor.attach(at(0x5985c3), function () {
  const sp = this.context.esp;
  const heroes = recips(sp.readPointer());
  emit({ ev: 'payout', n: heroes.length, heroes, amount: u(sp.add(4)), sum: u(sp.add(0x18)) });
});
// The split 0x597280 (cdecl: recipient vector*, f32 total), called by the
// death prize 0x43a220 and the flag payout; ret = the caller.
Interceptor.attach(at(0x597280), {
  onEnter(a) {
    splitting++;
    const sp = this.context.esp;
    emit({ ev: 'split', ret: hex(sp.readPointer()), total: u(sp.add(8)), heroes: recips(sp.add(4).readPointer()) });
  },
  onLeave() { splitting--; },
});
// The dead unit's take 0x597000 at 0x597064: edi = its Unit, [esp+0x10] =
// st(percent kept) (0x4e30b0), cards as below.
const card = (unit, off) => { try { const c = unit.add(off).readPointer(); return c.isNull() ? null : u(c.add(0x24)); } catch (e) { return null; } };
Interceptor.attach(at(0x597064), function () {
  const unit = this.context.edi;
  emit({ ev: 'take', unit: hex(unit), pct: u(this.context.esp.add(0x10)), tax: card(unit, 0x44), personal: card(unit, 0x48) });
});
// The death prize 0x43a220 after the unit take: [esp+0xc] = st(unit part).
Interceptor.attach(at(0x43a313), function () { emit({ ev: 'taken', unit_part: u(this.context.esp.add(0xc)) }); });
// Unit::GiveMoney 0x718280 (ecx = Unit, [esp+4] = f32 amount, ret 4): tax
// card +0x44, personal +0x48, money at card+0x20 (keeper) +4. Every call,
// with the cards before and after; split = inside 0x597280.
Interceptor.attach(at(0x718280), {
  onEnter(a) {
    const unit = this.context.ecx;
    this.rec = { ev: 'give', unit: hex(unit), ret: hex(this.context.esp.readPointer()), split: splitting > 0, amount: u(this.context.esp.add(4)), tax: card(unit, 0x44), personal: card(unit, 0x48) };
    this.unit = unit;
  },
  onLeave(r) {
    const o = this.rec; if (!o) return;
    o.ok = r.toUInt32() & 0xff; o.tax_after = card(this.unit, 0x44); o.personal_after = card(this.unit, 0x48);
    emit(o);
  },
});
send({ record_targets: true });
