// Record what several done-unverified rows of docs/gaps.md need, in one
// run (load with record_duty.js, record_items.js, record_exit.js,
// record_town.js and record_party.js). Only reads memory, except the city
// value sample, which calls 0x538690 on the main thread.
//
// Writes <tmp>/m2oracle-<pid>-rows.jsonl, one object per line; floats are
// raw u32 bits unless named *f:
//   {ev:"duty", t, from, u, un, b, bn, puts:[{amount, ok, m0, m1, get}]}
//       PayDuty transfer 0x4291d0 (arg1 unit, arg2 building; from = the
//       caller) and every put_card 0x4319f0 made inside it (the card's
//       money +0x24 before and after, can_get +8). No put = the transfer
//       returned early. (Run 29976 hooked the getters 0x429480 / 0x429590,
//       here and in record_items.js, and crawled at about 1 game second a
//       minute, so the card is read
//       only through the put.)
//   {ev:"caravan", t, money, picks:[{tag, b, bn}]}  CaravanBehaviour slot
//       21 0x4e8d70 with the GiveMoney 0x718280 amount and the market /
//       castle picks 0x5723a0 / 0x5721c0 inside it
//   {ev:"speed", t, f, p, e, n, d, fac, flag}
//       ApplySpeedFactor wrapper 0x4eaf00 (f "on") / 0x4eaf30 (f "off"),
//       ecx the slot's speed factor (+4 normal flag before, +8 factor);
//       p = the party of the enclosing Party update 0x4c00e0 (null when
//       called elsewhere) and d the follower's distance to its leader
//   {ev:"pupd", t, p, n}  Party update 0x4c00e0: occupied slots
//   {ev:"dead", t, k, e, n, lvl}  KingdomDeadUnits add 0x5a5950
//   {ev:"rez", t, g, a1, a2, ok, hp}  GraveManager::Resurrect 0x5a5e40 (hp = [current, max])
//   {ev:"rezhp", t, e, hp}   the same hero's health one second later
//   {ev:"rezcost", t, e, n, ret, price}  resurrection cost 0x5a5380 (arg2
//       the hero; ret eax = the out Money, price its slot 0 +4)
//   {ev:"kduty", t, k, duty, collect}  a kingdom's +0x4055c / +0x40560 as
//       0x516620 reads them, on first sight and on every change
//   {ev:"kset", t, f, v, bt}  ChangeMin{Duty,Collect}MoneyUserAction Apply
//   (dead and rezcost carry lvl: the Level extender +0x1c)
//   {ev:"pdtest", t, u, b, bn, st}  caravan PayDuty target checks (see below)
//   {ev:"dutygo", t, from, u, un, m}  PayDuty decision passed (0x516b20 from
//       0x516620): the unit and its tax card money
//   {ev:"city", t, v:[[k, f32]]}  every 10 s: city value 0x538690 for
//       kingdom ids 0..7 (a KingdomDescriptor {vt, id}), nonzero ones
'use strict';
const MAX = 300000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-rows.jsonl', 'a');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const at = (a) => ptr(a);
const hex = (p) => p.toString();
const tid = () => Process.getCurrentThreadId();
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const fl = (e, o) => { try { return e.add(o).readFloat(); } catch (x) { return NaN; } };
const safe = (f) => { try { return f(); } catch (x) { return null; } };

// Entity extender by index (as exec.js `ext`); the Level extender (index
// at 0xa12a0c) holds the level at +0x1c (0x5a5380 reads it through
// 0x46ebc0, default 1).
function extOf(e, idxAddr) {
  try {
    const t = e.add(0xa0).readPointer(); if (t.isNull()) return null;
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer(), i = ptr(idxAddr).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return null;
    const x = b.add(4 * i).readPointer(); return x.isNull() ? null : x;
  } catch (x) { return null; }
}
const levelOf = (e) => { const l = extOf(e, 0xa12a0c); return l ? safe(() => l.add(0x1c).readS32()) : null; };

// PayDuty transfer and its puts.
const duty = {};
Interceptor.attach(at(0x4291d0), {
  onEnter() {
    const sp = this.context.esp, u = sp.add(4).readPointer(), b = sp.add(8).readPointer();
    this.rec = { ev: 'duty', t: now(), from: hex(this.returnAddress), u: hex(u), un: nameOf(u), b: hex(b), bn: nameOf(b), puts: [] };
    duty[tid()] = this.rec;
  },
  onLeave() { delete duty[tid()]; emit(this.rec); },
});
Interceptor.attach(at(0x4319f0), {
  onEnter() {
    this.r = duty[tid()]; if (!this.r) return;
    const sp = this.context.esp; this.c = sp.add(4).readPointer();
    this.p = { amount: sp.add(8).readU32(), m0: safe(() => this.c.add(0x24).readU32()), get: safe(() => this.c.add(8).readU8()) };
  },
  onLeave(ret) {
    if (!this.r) return;
    this.p.ok = ret.toUInt32() & 0xff; this.p.m1 = safe(() => this.c.add(0x24).readU32());
    this.r.puts.push(this.p);
  },
});

// Caravan income.
const car = {};
Interceptor.attach(at(0x4e8d70), {
  onEnter() { this.rec = { ev: 'caravan', t: now(), money: null, picks: [] }; car[tid()] = this.rec; },
  onLeave() { delete car[tid()]; emit(this.rec); },
});
Interceptor.attach(at(0x718280), { onEnter() { const r = car[tid()]; if (r && r.money === null) r.money = this.context.esp.add(4).readU32(); } });
for (const [a, tag] of [[0x5723a0, 'market'], [0x5721c0, 'castle']]) {
  Interceptor.attach(at(a), {
    onEnter(args) { this.r = car[tid()]; this.b = args[0]; },
    onLeave(ret) { if (this.r && (ret.toUInt32() & 0xff)) this.r.picks.push({ tag, b: hex(this.b), bn: nameOf(this.b) }); },
  });
}

// Party speed factor.
const party = {};
Interceptor.attach(at(0x4c00e0), {
  onEnter() {
    const p = this.context.ecx; let k = 0, lead = null;
    const slots = [];
    for (let s = p.add(0x18); s.compare(p.add(0x98)) < 0; s = s.add(0x20)) {
      const e = safe(() => s.add(0x18).readPointer());
      if (!e || e.isNull() || s.add(4).readS32() === -1) continue;
      k++; if (s.add(8).readU8() !== 0) lead = e;
      slots.push(e);
    }
    party[tid()] = { p: hex(p), lead };
    if (k) emit({ ev: 'pupd', t: now(), p: hex(p), n: k });
  },
  onLeave() { delete party[tid()]; },
});
for (const [a, f] of [[0x4eaf00, 'on'], [0x4eaf30, 'off']]) {
  Interceptor.attach(at(a), { onEnter() {
    const o = this.context.ecx, e = this.context.esp.add(4).readPointer(), q = party[tid()];
    let d = null;
    if (q && q.lead) { const dx = fl(q.lead, 0x54) - fl(e, 0x54), dy = fl(q.lead, 0x58) - fl(e, 0x58); d = Math.round(Math.sqrt(dx * dx + dy * dy) * 100) / 100; }
    emit({ ev: 'speed', t: now(), f, p: q ? q.p : null, e: hex(e), n: nameOf(e), d, fac: safe(() => o.add(8).readU32()), flag: safe(() => o.add(4).readU8()) });
  } });
}

// Dead heroes and resurrection.
Interceptor.attach(at(0x5a5950), { onEnter() {
  const e = this.context.esp.add(4).readPointer();
  emit({ ev: 'dead', t: now(), k: hex(this.context.ecx), e: hex(e), n: nameOf(e), lvl: levelOf(e) });
} });
Interceptor.attach(at(0x5a5e40), {
  onEnter() { const sp = this.context.esp; this.rec = { ev: 'rez', t: now(), g: hex(this.context.ecx), a1: hex(sp.add(4).readPointer()), a2: hex(sp.add(8).readPointer()) }; },
  onLeave(ret) {
    this.rec.ok = ret.toUInt32() & 0xff;
    // Health after it (the Health extender at 0xa0f118: +0x1c current,
    // +0x24 max), at once and one second later: 0x56d260 sets max * 0.8 [O].
    const e = ptr(this.rec.a1), hp = () => { const h = extOf(e, 0xa0f118); return h ? safe(() => [h.add(0x1c).readFloat(), h.add(0x24).readFloat()]) : null; };
    this.rec.hp = hp(); emit(this.rec);
    const r = { ev: 'rezhp', e: this.rec.a1 };
    setTimeout(() => { r.t = now(); r.hp = hp(); emit(r); }, 1000);
  },
});
Interceptor.attach(at(0x5a5380), {
  onEnter() { const e = this.context.esp.add(8).readPointer(); this.rec = { ev: 'rezcost', t: now(), e: hex(e), n: nameOf(e), lvl: levelOf(e) }; },
  // ret = the out Money (eax = arg1); money slot 0 at +4 (0x4b1120).
  onLeave(ret) { this.rec.ret = hex(ret); this.rec.price = safe(() => ret.add(4).readU32()); emit(this.rec); },
});

// Kingdom duty thresholds as 0x516620 reads them: 0x654b60 returns the
// unit's kingdom at 0x51682f; log +0x4055c min_duty_money and +0x40560
// min_collect_money whenever they differ from the last values seen for
// that kingdom. And every ChangeMinDuty/CollectMoneyUserAction Apply
// (0x657370 / 0x6573a0: value at action +4) with its call stack.
const kseen = {};
Interceptor.attach(at(0x654b60), { onLeave(ret) {
  if (!this.returnAddress.equals(at(0x51682f)) || ret.isNull()) return;
  const d = safe(() => ret.add(0x4055c).readU32()), c = safe(() => ret.add(0x40560).readU32()), k = hex(ret);
  if (kseen[k] && kseen[k][0] === d && kseen[k][1] === c) return;
  kseen[k] = [d, c];
  emit({ ev: 'kduty', t: now(), k, duty: d, collect: c });
} });
for (const [a, f] of [[0x657370, 'duty'], [0x6573a0, 'collect']]) {
  Interceptor.attach(at(a), { onEnter() {
    const v = safe(() => this.context.ecx.add(4).readU32());
    const bt = safe(() => Thread.backtrace(this.context, Backtracer.ACCURATE).slice(0, 8).map(hex));
    emit({ ev: 'kset', t: now(), f, v, bt });
  } });
}

// PayDuty target search, per building (0x516d30, this = PayDutyTestFunctor,
// [this+8]+0x28 = unit, arg = building) [O, REA assembly]. The checks in
// order, each logged by its return address inside 0x516d30:
//   cls 0x571fe0 (any class of the list; ret 0x516d57), rel 0x5575d0(unit,b,3)
//   (0x516d7b), ext: inline extender +0x18 test (passed when 0x429590 is
//   reached, 0x516dbd), s1 0x544290 (0x516dc9, must be false), s2 0x544380
//   (0x516dd4, must be false), t 0x5724c0 (0x516dfa) or a 0x431990
//   (0x516e0f), ok: 0x79bab0 (0x516e1b) adds the building.
// Caravans only; one line per (caravan, building) whenever the outcome changes:
//   {ev:"pdtest", t, u, b, bn, st:{cls,rel,ext,s1,s2,t,a,ok}}
const pdState = {}; // threadId -> current record
const pdLast = {};
Interceptor.attach(at(0x516d30), {
  onEnter() {
    const b = this.context.esp.add(4).readPointer();
    const u = safe(() => this.context.ecx.add(8).readPointer().add(0x28).readPointer());
    if (!u || (nameOf(u) || '').indexOf('caravan') < 0) return;
    this.rec = { u: hex(u), b: hex(b), bn: nameOf(b), st: {} };
    pdState[this.threadId] = this.rec;
  },
  onLeave() {
    if (!this.rec) return;
    delete pdState[this.threadId];
    const r = this.rec, k = r.u + r.b, v = JSON.stringify(r.st);
    if (pdLast[k] === v) return;
    pdLast[k] = v;
    emit({ ev: 'pdtest', t: now(), u: r.u, b: r.b, bn: r.bn, st: r.st });
  },
});
for (const [fn, ret, key] of [[0x571fe0, 0x516d57, 'cls'], [0x5575d0, 0x516d7b, 'rel'], [0x429590, 0x516dbd, 'ext'],
  [0x544290, 0x516dc9, 's1'], [0x544380, 0x516dd4, 's2'], [0x5724c0, 0x516dfa, 't'], [0x431990, 0x516e0f, 'a'], [0x79bab0, 0x516e1b, 'ok']]) {
  Interceptor.attach(at(fn), { onLeave(rv) {
    if (!this.returnAddress.equals(at(ret))) return;
    const r = pdState[this.threadId]; if (!r) return;
    if (key === 'ext' || key === 'ok') r.st[key] = 1;
    else if (key === 'cls') r.st.cls = (r.st.cls || 0) | (rv.toInt32() & 0xff);
    else r.st[key] = rv.toInt32() & 0xff;
  } });
}

// PayDuty decision: 0x516620 calls 0x516b20 only when the tax card is not
// below the threshold; [esp+4] the task (+0x28 its unit), [esp+0xc] the
// card (money +0x24).
Interceptor.attach(at(0x516b20), { onEnter() {
  const sp = this.context.esp, task = sp.add(4).readPointer(), c = sp.add(12).readPointer();
  const u = safe(() => task.add(0x28).readPointer());
  emit({ ev: 'dutygo', t: now(), from: hex(this.returnAddress), u: u ? hex(u) : null, un: u ? nameOf(u) : null, m: safe(() => c.add(0x24).readU32()) });
} });

// City value (0x538690, cdecl, float in st0), sampled from the main
// thread right after a quant. Off: in run 29976 every kingdom read the
// same 7.36e-22, so the float return did not come back [R].
const CITY = false;
if (CITY) {
const cityValue = new NativeFunction(at(0x538690), 'float', ['pointer'], 'mscdecl');
const desc = Memory.alloc(16);
let lastCity = -1;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onLeave() {
  const t = now();
  if (t < 0 || (lastCity >= 0 && t - lastCity < 10000)) return;
  lastCity = t;
  const v = [];
  for (let k = 0; k < 8; k++) {
    desc.writeU32(0); desc.add(4).writeU32(k);
    const f = safe(() => cityValue(desc));
    if (f) v.push([k, f]);
  }
  emit({ ev: 'city', t, v });
} });
}
