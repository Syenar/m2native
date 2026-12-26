// Record protect-order day payouts and explore-flag rewards
// (docs/gameplay.md 5.4.3 and 8.3.5). Load once a mission is in
// GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-flags.jsonl, one object per line; floats are
// raw u32 bits:
//   {ev:"pday0", flag, orders:[[order, days, prize]]}
//       the protect day tick 0x597d10 (vt[12] of the flag) on entry: every
//       order (0x38 bytes from flag +0x38..+0x3c; info days +0x20, prize
//       +0x24)
//   {ev:"pshare", per, n, amounts:[...], ok}
//       0x597730 called from the day tick: per = the f32 share argument,
//       n = the heroes 0x5975e0 found (0 when none), amounts = the AddMoney
//       0x718280 arguments of the split 0x597280, ok = the result
//   {ev:"pday", order, days, prize}
//       event 0x6ad15d (sent after each order's day): the order after it
//   {ev:"pday1", flag, n}  the day tick returned; n = orders left
//   {ev:"ppay", order, days, prize0, per, prize1}
//       the paid branch of 0x597d10 (0x597f55..0x597f79): prize before, the
//       f32 per-day share and the prize stored at 0x597f76
//   {ev:"explore", flag, done, prize, amount}
//       ExploreFlag completion 0x59a670: the completed flag (+0x5c) and the
//       prize (+0x48) on entry, amount = the AddMoney argument (absent when
//       nothing was paid)
'use strict';
const MAX = 100000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-flags.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const hex = (p) => '0x' + p.toString(16);
const tid = () => Process.getCurrentThreadId();
const inRange = (a, lo, hi) => { const x = a.toUInt32(); return x >= lo && x <= hi; };

const orders = (flag) => {
  const r = [];
  const b = flag.add(0x38).readPointer(), e = flag.add(0x3c).readPointer();
  if (b.isNull()) return r;
  for (let p = b; p.compare(e) < 0 && r.length < 64; p = p.add(0x38)) r.push([hex(p), p.add(0x20).readS32(), u(p.add(0x24))]);
  return r;
};
const day = {};
Interceptor.attach(ptr(0x597d10), {
  onEnter() { this.flag = this.context.ecx; day[tid()] = true; emit({ ev: 'pday0', flag: hex(this.flag), orders: orders(this.flag) }); },
  onLeave() { delete day[tid()]; emit({ ev: 'pday1', flag: hex(this.flag), n: orders(this.flag).length }); },
});
const share = {};
Interceptor.attach(ptr(0x597730), {
  onEnter() {
    if (!inRange(this.returnAddress, 0x597d10, 0x59803b)) return;
    this.rec = { ev: 'pshare', per: u(this.context.esp.add(0xc)), n: 0, amounts: [] };
    share[tid()] = this.rec;
  },
  onLeave(ret) {
    if (!this.rec) return;
    delete share[tid()];
    this.rec.ok = ret.toUInt32() & 0xff;
    emit(this.rec);
  },
});
// The split 0x597280(vector, total). Frida reports a wrong return address
// for this entry (it starts with fldz), so the call is matched by the
// 0x597730 call in progress instead.
const split = {};
Interceptor.attach(ptr(0x597280), {
  onEnter() {
    const r = share[tid()]; if (!r) return;
    const v = this.context.esp.add(4).readPointer();
    const b = v.add(4).readPointer();
    r.n = b.isNull() ? 0 : v.add(8).readPointer().sub(b).toInt32() >> 2;
    r.total = u(this.context.esp.add(8));
    split[tid()] = r; this.on = true;
  },
  onLeave() { if (this.on) delete split[tid()]; },
});
const expl = {};
Interceptor.attach(ptr(0x718280), function () {
  const amt = u(this.context.esp.add(4));
  if (split[tid()]) split[tid()].amounts.push(amt);
  // The first AddMoney inside 0x59a670 (return addresses are not used: Frida
  // misreports them when several scripts hook the same entry).
  else if (expl[tid()] && expl[tid()].amount === undefined) expl[tid()].amount = amt;
});
Interceptor.attach(ptr(0x59a670), {
  onEnter() {
    const f = this.context.ecx;
    this.rec = { ev: 'explore', flag: hex(f), done: f.add(0x5c).readU8(), prize: u(f.add(0x48)) };
    expl[tid()] = this.rec;
  },
  onLeave() { delete expl[tid()]; emit(this.rec); },
});
const evCtor = Process.getModuleByName('base.dll').getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z');
Interceptor.attach(evCtor, function () {
  if (this.context.esp.add(4).readU32() !== 0x6ad15d || !day[tid()]) return;
  const o = this.context.esp.add(8).readPointer().readPointer();
  emit({ ev: 'pday', order: hex(o), days: o.add(0x20).readS32(), prize: u(o.add(0x24)) });
});
// The paid branch of the day tick: 0x597f55 `fld [esi+0x24]` (esi = order,
// [esp+0x1c] = per as f32) and 0x597f79 `add [esi+0x20], -1` after the store.
const pay = {};
Interceptor.attach(ptr(0x597f55), function () {
  const o = this.context.esi;
  pay[tid()] = { ev: 'ppay', order: hex(o), days: o.add(0x20).readS32(), prize0: u(o.add(0x24)), per: u(this.context.esp.add(0x1c)) };
});
Interceptor.attach(ptr(0x597f79), function () {
  const r = pay[tid()]; if (!r) return;
  delete pay[tid()];
  r.prize1 = u(this.context.esi.add(0x24));
  emit(r);
});
// Fear flags (docs/gameplay.md flags; m2-game targets/flags.rs FearFlag):
// the day tick 0x599e40 (ecx = the flag; days obj+0x44, prize obj+0x48;
// removed when days < 1, 0x599c80) and the emission 0x599e90 on the safety
// field's emit event, with the game time (eQuantControl +0x40 from the last
// NextQuant).
//   {ev:"fday", t, flag, days0, days1, prize}   floats as raw bits
//   {ev:"femit", t, flag, days, prize}         at most one per flag every 5 s
let fqc = null;
Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { fqc = this.context.ecx; } });
const fnow = () => (fqc ? fqc.add(0x40).readU32() : -1);
Interceptor.attach(ptr(0x599e40), {
  onEnter() { this.f = this.context.ecx; this.d0 = this.f.add(0x44).readS32(); },
  onLeave() { let d1 = null; try { d1 = this.f.add(0x44).readS32(); } catch (e) {} emit({ ev: 'fday', t: fnow(), flag: hex(this.f), days0: this.d0, days1: d1, prize: u(this.f.add(0x48)) }); },
});
const femitLast = {};
Interceptor.attach(ptr(0x599e90), { onEnter() {
  const f = this.context.ecx, t = fnow(), k = hex(f);
  if (femitLast[k] !== undefined && t - femitLast[k] < 5000) return; // one a 5 s per flag
  femitLast[k] = t;
  try { emit({ ev: 'femit', t: fnow(), flag: hex(f), days: f.add(0x44).readS32(), prize: u(f.add(0x48)) }); } catch (e) {}
} });
send({ record_flags: true });
