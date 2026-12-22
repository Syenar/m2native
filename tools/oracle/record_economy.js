// Record treasure payments and building prices (docs/gameplay.md section
// 8.5.1 items 1 and 2). Load once a mission is in GameStateLevel. Only
// reads memory.
//
// Writes <tmp>/m2oracle-<pid>-economy.jsonl, one object per line; floats
// are raw u32 bits; a keeper is {vt, m, w, pr} (vtable, money +4, wood
// +0xc, present flags +0x14/+0x15 as a u16):
//   {ev:"consts", coef, step}
//       m2BuildingCostChangeCoefficient (f32 at 0xac04c4) and the price
//       rounding step (0x87ff78)
//   {ev:"pay", payer, cost, recv, throw, ok, payer1, recv1}
//       Pay 0x4b1280 (thiscall on the payer); payer1 / recv1 = the
//       keepers on return (recv null without a receiver)
//   {ev:"price", base, count, out}
//       CommodityBuilding::GetCost 0x4ce130: base = the shops.set cost
//       (after 0x58c620), count = the kingdom's buildings of that entity
//       (0x538110), out = the price on return
'use strict';
const MAX = 50000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-economy.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const keeper = (p) => p.isNull() ? null : { vt: u(p), m: u(p.add(4)), w: u(p.add(0xc)), pr: p.add(0x14).readU16() };
const tid = () => Process.getCurrentThreadId();
emit({ ev: 'consts', coef: u(ptr(0xac04c4)), step: u(ptr(0x87ff78)) });

Interceptor.attach(ptr(0x4b1280), {
  onEnter() {
    const sp = this.context.esp;
    this.p = this.context.ecx;
    this.r = sp.add(8).readPointer();
    this.rec = { ev: 'pay', payer: keeper(this.p), cost: keeper(sp.add(4).readPointer()), recv: keeper(this.r), throw: sp.add(0xc).readU8() };
  },
  onLeave(ret) {
    const r = this.rec;
    r.ok = ret.toInt32() & 0xff;
    r.payer1 = keeper(this.p);
    r.recv1 = keeper(this.r);
    emit(r);
  },
});

const price = {};
Interceptor.attach(ptr(0x4ce130), {
  onEnter() {
    this.out = this.context.esp.add(4).readPointer();
    this.rec = { ev: 'price' };
    price[tid()] = this.rec;
  },
  onLeave() {
    delete price[tid()];
    this.rec.out = keeper(this.out);
    emit(this.rec);
  },
});
// push 0xacad98, just after 0x58c620 filled the local cost keeper.
Interceptor.attach(ptr(0x4ce163), function () {
  const r = price[tid()];
  if (r) r.base = keeper(this.context.esp.add(0x10));
});
Interceptor.attach(ptr(0x538110), {
  onEnter() { this.rec = this.returnAddress.toInt32() === 0x4ce185 ? price[tid()] : null; },
  onLeave(ret) { if (this.rec) this.rec.count = ret.toInt32() >>> 0; },
});
send({ record_economy: true });
