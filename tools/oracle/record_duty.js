// Record taxes, duty, days and daily building income (docs/gameplay.md
// sections 7.3.5-7.3.7, 7.4.2 and 8.5.2/8.5.3). Load once a mission is in
// GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-duty.jsonl, one object per line; floats are
// raw u32 bits; a keeper is {vt, m, w, pr} (vtable, money +4, wood +0xc,
// present flags +0x14/+0x15 as a u16); a card is {ty, get, put, cls, k}
// (type +4, CanGetFromCard +8, CanPutToCard +9, class tags +0x14..+0x18,
// keeper +0x20); a machine is {vt, acc:[[tags], [tags]], own:[k, k] or
// null} (acceptable lists at +4 + type*0x10, default accounts at +0x24 +
// type*0x1c):
//   {ev:"consts", long}  m2LongDay (f32 at 0xad08f8)
//   {ev:"put", ret, card, amount, skip, mach, tr, ok, card1, mach1, tr1}
//       BuildingLogic put_card 0x4319f0 (duty payment): tr / tr1 = the
//       castle machine's treasury keeper (found at 0x431638) before and
//       after, when the castle Put ran
//   {ev:"get", ret, card, amount, mach, ok, card1, mach1}
//       BuildingLogic get_to_card 0x431a30 (tax collection)
//   {ev:"day", now, d0, t0, d1, t1}
//       DaysCounter quant 0x677a90 when it armed or fired: day +0x10 and
//       deadline +0x14 before and after
//   {ev:"income", gen:[m, w], adds:[[kind, f32]], k0, k1}
//       TreasuresGenerator::Pay 0x724c00: the generator's per-day amounts
//       (+0x20, +0x24), the keeper Add calls made at 0x724d03 (logged at
//       0x724d00: kind, f32 amount) and the keeper
//       before the first and after the last
'use strict';
const MAX = 200000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-duty.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const hex = (p) => '0x' + p.toString(16);
const keeper = (p) => p.isNull() ? null : { vt: u(p), m: u(p.add(4)), w: u(p.add(0xc)), pr: p.add(0x14).readU16() };
const tags = (b, e) => { const r = []; if (b.isNull()) return r; for (let p = b; p.compare(e) < 0 && r.length < 64; p = p.add(4)) r.push(u(p)); return r; };
const card = (c) => c.isNull() ? null : { ty: u(c.add(4)), get: c.add(8).readU8(), put: c.add(9).readU8(), cls: tags(c.add(0x14).readPointer(), c.add(0x18).readPointer()), k: keeper(c.add(0x20)) };
const DEFAULT_VT = 0x884538;
const machine = (m) => {
  const vt = u(m);
  const acc = [0, 1].map((t) => { const l = m.add(4 + t * 0x10); return tags(l.add(4).readPointer(), l.add(8).readPointer()); });
  return { vt, acc, own: vt === DEFAULT_VT ? [0, 1].map((t) => keeper(m.add(0x24 + t * 0x1c))) : null };
};
const tid = () => Process.getCurrentThreadId();
const now = () => ptr(0x87d090).readPointer().readU32();
emit({ ev: 'consts', long: u(ptr(0xad08f8)) });

const cur = {};
Interceptor.attach(ptr(0x4319f0), {
  onEnter() {
    const sp = this.context.esp;
    this.m = this.context.ecx; this.c = sp.add(4).readPointer();
    this.rec = { ev: 'put', ret: hex(this.returnAddress), card: card(this.c), amount: u(sp.add(8)), skip: sp.add(0xc).readU8(), mach: machine(this.m) };
    cur[tid()] = this.rec;
  },
  onLeave(ret) {
    const r = this.rec; delete cur[tid()];
    r.ok = ret.toUInt32() & 0xff; r.card1 = card(this.c); r.mach1 = machine(this.m);
    if (r.trp) { r.tr1 = keeper(r.trp); delete r.trp; }
    emit(r);
  },
});
// Castle Put 0x431630: eax = the treasury keeper looked up by account id.
Interceptor.attach(ptr(0x431638), function () {
  const r = cur[tid()]; if (!r) return;
  const k = this.context.eax;
  r.tr = keeper(k); if (!k.isNull()) r.trp = k;
});
Interceptor.attach(ptr(0x431a30), {
  onEnter() {
    const sp = this.context.esp;
    this.m = this.context.ecx; this.c = sp.add(4).readPointer();
    this.rec = { ev: 'get', ret: hex(this.returnAddress), card: card(this.c), amount: u(sp.add(8)), mach: machine(this.m) };
  },
  onLeave(ret) {
    const r = this.rec;
    r.ok = ret.toUInt32() & 0xff; r.card1 = card(this.c); r.mach1 = machine(this.m);
    emit(r);
  },
});

Interceptor.attach(ptr(0x677a90), {
  onEnter() {
    const c = this.context.ecx; this.c = c;
    this.d0 = c.add(0x10).readS32(); this.t0 = u(c.add(0x14));
  },
  onLeave() {
    const d1 = this.c.add(0x10).readS32(), t1 = u(this.c.add(0x14));
    if (d1 !== this.d0 || t1 !== this.t0) emit({ ev: 'day', now: now(), d0: this.d0, t0: this.t0, d1, t1 });
  },
});

const inc = {};
Interceptor.attach(ptr(0x724c00), {
  onEnter() {
    const g = this.context.ecx;
    this.rec = { ev: 'income', gen: [u(g.add(0x20)), u(g.add(0x24))], adds: [] };
    inc[tid()] = this.rec;
  },
  onLeave() {
    const r = this.rec; delete inc[tid()];
    if (r.kp) { r.k1 = keeper(r.kp); delete r.kp; }
    emit(r);
  },
});
// Before the keeper Add call (virtual +0x10, `call eax` at 0x724d03):
// 0x724d00 `push esi; mov ecx, edi; call eax`, with edi = keeper, esi =
// kind and the f32 amount already stored at [esp].
Interceptor.attach(ptr(0x724d00), function () {
  const r = inc[tid()]; if (!r) return;
  const k = this.context.edi;
  if (!r.kp) { r.kp = k; r.k0 = keeper(k); }
  r.adds.push([this.context.esi.toUInt32(), u(this.context.esp)]);
});
send({ record_duty: true });
