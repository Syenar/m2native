// Record hero shopping, potions, hire fees, upgrade income and the
// kingdom income bonus (docs/gameplay.md 7.2.3, 7.4.1, 7.4.2, 7.5). Load
// once a mission is in GameStateLevel, together with record_duty.js for
// the daily incomes. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-shop.jsonl, one object per line; floats are
// raw u32 bits; a keeper is {vt, m, w, pr} (vtable, money +4, wood +0xc,
// present flags +0x14/+0x15 as a u16):
//   {ev:"needs", hero, pairs:[[f32 deficit, type]]}
//       Purchaser needs 0x4fbce0(out, hero) on return (the sorted pairs)
//   {ev:"choose", hero, hname, shop, sname, ok, ty}
//       purchase choice 0x4fbf00(hero, shop, &type, ...) and its result
//   {ev:"order", fn, ty, ecx, buyer, hname, tag, com, payer, price, payer1,
//    acc, added, acc1}
//       seller order making: 0x582b90 (fn 0) and the Purchaser's template
//       copies (fn = their address); the throwing Pay 0x4b13d0 inside (ecx
//       = payer keeper, [esp+4] = price) and the seller account AddAll
//       0x4b1380 inside; com = the commodity 0x58a8f0 found (its Cost +0x5c,
//       time +0xa4, the strings in its first 0x120 bytes)
//   {ev:"additem", inv, owner, oname, item, ivt, strs, eff}
//       M2Inventory::AddItem 0x6483c0 (ecx inventory, [esp+4] item):
//       item vtable, strings in the item's first 0x140 bytes and the 0x30
//       bytes of EffectorParams at +0x14
//   {ev:"remitem", inv, item, ivt}  RemoveItem 0x648640
//   {ev:"deliver", fn, cb}  BuyWeaponOrderCallback 0x580e30, BuyArmour 0x585290
//   {ev:"potion", kind, item, owner, oname, eff, set:{cur0, min, max, arg, cur1}}
//       HealthPotion use 0x6506e0 (Health::SetValue 0x56d260 inside) and
//       ManaPotion use 0x64f900 (Mana set 0x5694d0 inside); eff = item +0x114
//   {ev:"kadd", k, kind, d, m0, m1, bt} / {ev:"kset", k, kind, v, m0, m1, bt}
//       Kingdom::Add 0x6563a0 / Set 0x656320 with the caller chain
//   {ev:"bonus", k, pct, secs, now, dl0, pc0, dl1, pc1}
//       Kingdom SetIncomeBonus 0x656860 (deadline +0x40564, percent +0x40568)
//   {ev:"incb", gen, m, w, now, k, b0:{dl, pc}, b1, adds:[[fn, kind, f32, m0]]}
//       TreasuresGenerator::Pay 0x724c00: per-day (+0x20, +0x24), the owner
//       kingdom's bonus fields around GetIncomeBonus 0x656820, and the
//       keeper Adds made (base 0x4b1150 / Kingdom 0x6563a0)
//   {ev:"upg", gen, m, w, args, m1, w1}  generator per-day add 0x724880
//   {ev:"upgslot", ecx, a1}  upgrade slot apply 0x53b2e0
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-shop.jsonl', 'a');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const hex = (p) => '0x' + p.toString(16);
const tid = () => Process.getCurrentThreadId();
const now = () => ptr(0x87d090).readPointer().readU32();
const keeper = (p) => { try { return p.isNull() ? null : { vt: u(p), m: u(p.add(4)), w: u(p.add(0xc)), pr: p.add(0x14).readU16() }; } catch (e) { return null; } };
const stdString = (s) => (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
// MSVC 8 std::string candidates in [p, p+len): {alloc, buf/ptr (16), size, cap}.
const strs = (p, len) => {
  const r = [];
  for (let o = 0; o + 0x1c <= len; o += 4) {
    try {
      const size = p.add(o + 0x14).readU32(), cap = p.add(o + 0x18).readU32();
      if (size === 0 || size > 80 || cap < 15 || cap < size || cap > 4096) continue;
      const t = (cap >= 16 ? p.add(o + 4).readPointer() : p.add(o + 4)).readCString(size);
      if (t && t.length === size && /^[\x20-\x7e]+$/.test(t)) r.push([o, t]);
    } catch (e) {}
  }
  return r;
};
const dwords = (p, k) => { const r = []; try { for (let i = 0; i < k; i++) r.push(u(p.add(i * 4))); } catch (e) {} return r; };
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.FUZZY).slice(0, 6).map(hex); } catch (e) { return []; } };

// Purchaser needs and choice.
Interceptor.attach(ptr(0x4fbce0), {
  onEnter() { this.o = this.context.esp.add(4).readPointer(); this.h = this.context.esp.add(8).readPointer(); },
  onLeave() {
    const pairs = [];
    try {
      const b = this.o.add(4).readPointer(), e = this.o.add(8).readPointer();
      for (let p = b; p.compare(e) < 0 && pairs.length < 32; p = p.add(8)) pairs.push([u(p), u(p.add(4))]);
    } catch (x) {}
    emit({ ev: 'needs', hero: hex(this.h), hname: nameOf(this.h), pairs });
  },
});
Interceptor.attach(ptr(0x4fbf00), {
  onEnter() {
    const sp = this.context.esp;
    this.h = sp.add(4).readPointer(); this.s = sp.add(8).readPointer(); this.t = sp.add(0xc).readPointer();
  },
  onLeave(ret) {
    let ty = null; try { ty = u(this.t); } catch (e) {}
    emit({ ev: 'choose', hero: hex(this.h), hname: nameOf(this.h), shop: hex(this.s), sname: nameOf(this.s), ok: ret.toUInt32() & 0xff, ty });
  },
});

// Orders: 0x582b90, the order action's copies 0x57d390 / 0x57d620 /
// 0x57d8b0 (called from its ctor 0x57cdf0; the kingdom's hires and
// services pay there) and the Purchaser's template copies (0x4fb9a0 calls
// one per commodity type: armour 0x4fe980, weapon 0x4fec10, action
// 0x4feea0, artefact 0x4ff130, enchant 0x4ff3c0, potion 0x4ff650, elixir
// 0x4ff8e0).
const ord = {};
const PURCHASER = [0x4fe980, 0x4fec10, 0x4feea0, 0x4ff130, 0x4ff3c0, 0x4ff650, 0x4ff8e0];
for (const fn of [0x582b90, 0x57d390, 0x57d620, 0x57d8b0].concat(PURCHASER)) {
  Interceptor.attach(ptr(fn), {
    onEnter() {
      const sp = this.context.esp;
      const r = { ev: 'order', fn: hex(ptr(fn)), ty: sp.add(8).readS32(), ecx: hex(this.context.ecx) };
      try { const tg = sp.add(4).readPointer(); r.tag = hex(tg); r.tagd = dwords(tg.readPointer(), 12); r.tags = strs(tg.readPointer(), 0x40); } catch (e) {}
      // The 5th argument is the buying entity (null for the kingdom's own
      // orders); the seller is credited only when it is set (cmp [esp+0x68],
      // 0 at 0x582c65 / 0x57d6f5).
      try { const h = sp.add(0x14).readPointer(); r.buyer = hex(h); r.hname = h.isNull() ? null : nameOf(h); } catch (e) {}
      r.bt = bt(this.context);
      this.rec = r; ord[tid()] = r;
    },
    onLeave() {
      delete ord[tid()];
      const r = this.rec;
      if (r.pp) { r.payer1 = keeper(r.pp); delete r.pp; }
      if (r.ap) { r.acc1 = keeper(r.ap); delete r.ap; }
      emit(r);
    },
  });
}
Interceptor.attach(ptr(0x58a8f0), {
  onLeave(ret) {
    const r = ord[tid()]; if (!r || r.com || ret.isNull()) return;
    r.com = { p: hex(ret), vt: u(ret), ver: u(ret.add(4)), cost: keeper(ret.add(0x5c)), time: u(ret.add(0xa4)), strs: strs(ret, 0x120) };
  },
});
Interceptor.attach(ptr(0x4b13d0), function () {
  const r = ord[tid()]; if (!r || r.pp) return;
  r.pp = this.context.ecx; r.payer = keeper(r.pp); r.price = keeper(this.context.esp.add(4).readPointer());
});
Interceptor.attach(ptr(0x4b1380), function () {
  const r = ord[tid()]; if (!r || r.ap) return;
  r.ap = this.context.ecx; r.acc = keeper(r.ap); r.added = keeper(this.context.esp.add(4).readPointer());
});

// Inventory.
const owner = (inv) => { try { return inv.add(4).readPointer(); } catch (e) { return ptr(0); } };
Interceptor.attach(ptr(0x6483c0), function () {
  const inv = this.context.ecx, it = this.context.esp.add(4).readPointer();
  const o = owner(inv);
  emit({ ev: 'additem', inv: hex(inv), owner: hex(o), oname: nameOf(o), item: hex(it), ivt: u(it), strs: strs(it, 0x140), eff: dwords(it.add(0x14), 12), raw: dwords(it, 0x50) });
});
Interceptor.attach(ptr(0x648640), function () {
  const it = this.context.esp.add(4).readPointer();
  emit({ ev: 'remitem', inv: hex(this.context.ecx), item: hex(it), ivt: (() => { try { return u(it); } catch (e) { return null; } })() });
});
for (const fn of [0x580e30, 0x585290]) Interceptor.attach(ptr(fn), function () { emit({ ev: 'deliver', fn: hex(ptr(fn)), cb: hex(this.context.ecx), now: now() }); });

// Potions.
const pot = {};
for (const [fn, kind] of [[0x6506e0, 'health'], [0x64f900, 'mana']]) {
  Interceptor.attach(ptr(fn), {
    onEnter() {
      const it = this.context.ecx, o = it.add(0xe8).readPointer();
      this.rec = { ev: 'potion', kind, item: hex(it), owner: hex(o), oname: nameOf(o), eff: u(it.add(0x114)), now: now() };
      pot[tid()] = this.rec;
    },
    onLeave() { delete pot[tid()]; emit(this.rec); },
  });
}
for (const fn of [0x56d260, 0x5694d0]) {
  Interceptor.attach(ptr(fn), {
    onEnter() {
      const r = pot[tid()]; this.r = null; if (!r || r.set) return;
      const h = this.context.ecx; this.r = r; this.h = h;
      r.set = { fn: hex(ptr(fn)), cur0: u(h.add(0x1c)), min: u(h.add(0x20)), max: u(h.add(0x24)), arg: u(this.context.esp.add(4)), raw: dwords(h, 12) };
    },
    onLeave() { if (this.r) this.r.set.cur1 = u(this.h.add(0x1c)); },
  });
}

// Kingdom treasury.
const kf = (k) => ({ dl: u(k.add(0x40564)), pc: u(k.add(0x40568)) });
Interceptor.attach(ptr(0x6563a0), {
  onEnter() { const sp = this.context.esp; this.k = this.context.ecx; this.rec = { ev: 'kadd', k: hex(this.k), kind: u(sp.add(4)), d: u(sp.add(8)), m0: u(this.k.add(4)), bt: bt(this.context), now: now() }; },
  onLeave() { this.rec.m1 = u(this.k.add(4)); emit(this.rec); },
});
Interceptor.attach(ptr(0x656320), {
  onEnter() { const sp = this.context.esp; this.k = this.context.ecx; this.rec = { ev: 'kset', k: hex(this.k), kind: u(sp.add(4)), v: u(sp.add(8)), m0: u(this.k.add(4)), bt: bt(this.context), now: now() }; },
  onLeave() { this.rec.m1 = u(this.k.add(4)); emit(this.rec); },
});
Interceptor.attach(ptr(0x656860), {
  onEnter() { const sp = this.context.esp; this.k = this.context.ecx; this.rec = Object.assign({ ev: 'bonus', k: hex(this.k), a1: u(sp.add(4)), a2: u(sp.add(8)), now: now() }, { b0: kf(this.k) }); },
  onLeave() { this.rec.b1 = kf(this.k); emit(this.rec); },
});
const inc = {};
Interceptor.attach(ptr(0x724c00), {
  onEnter() {
    const g = this.context.ecx;
    this.rec = { ev: 'incb', gen: hex(g), m: u(g.add(0x20)), w: u(g.add(0x24)), now: now(), adds: [] };
    inc[tid()] = this.rec;
  },
  onLeave() { delete inc[tid()]; emit(this.rec); },
});
// GetIncomeBonus 0x656820 inside (ecx = kingdom): its fields before and
// after (it clears an expired deadline), and the keeper Adds (base Add
// 0x4b1150 for building accounts, Kingdom::Add 0x6563a0 for the castle).
Interceptor.attach(ptr(0x656820), {
  onEnter() { const r = inc[tid()]; this.r = r; if (r) { this.k = this.context.ecx; r.k = hex(this.k); r.b0 = kf(this.k); } },
  onLeave() { if (this.r) this.r.b1 = kf(this.k); },
});
for (const fn of [0x4b1150, 0x6563a0]) Interceptor.attach(ptr(fn), function () {
  const r = inc[tid()]; if (!r) return;
  const sp = this.context.esp;
  r.adds.push([hex(ptr(fn)), u(sp.add(4)), u(sp.add(8)), u(this.context.ecx.add(4))]);
});

// Upgrades.
Interceptor.attach(ptr(0x724880), {
  onEnter() { const g = this.context.ecx; this.g = g; this.rec = { ev: 'upg', gen: hex(g), m: u(g.add(0x20)), w: u(g.add(0x24)), args: dwords(this.context.esp.add(4), 3), bt: bt(this.context) }; },
  onLeave() { this.rec.m1 = u(this.g.add(0x20)); this.rec.w1 = u(this.g.add(0x24)); emit(this.rec); },
});
Interceptor.attach(ptr(0x53b2e0), function () { emit({ ev: 'upgslot', ecx: hex(this.context.ecx), a: dwords(this.context.esp.add(4), 2), now: now() }); });
send({ record_shop: true });
