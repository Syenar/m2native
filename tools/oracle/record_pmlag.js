// Record when a production order finishes at the seller and when the
// ProductionManager sees it done (docs/gameplay.md 6.18, order flow steps 4
// and 5: "the PM sees a completion one quant after the seller"). Load once a
// mission is in GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-pmlag.jsonl, one object per line; now =
// eQuantImpl::current (game ms, pointer at 0x87d090), q = PM quant count:
//   {ev:"pmq", q, now}
//       PM quant 0x57df70 entry (only logged while something is pending)
//   {ev:"sdone", q, now, uid, ct, p}
//       TradeOrderWithCallback 0x5890b0 left with progress p >= 1 (the
//       callback has fired): uid = order +0x24, ct = commodity type +0x40
//   {ev:"isdone", q, now, uid, ct, ty, r}
//       IsDone 0x57bd50 of a request (uid +0x40, ct +0x34, type +0xc): the
//       first false and the first true per uid
'use strict';
const MAX = 100000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-pmlag.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const now = () => ptr(0x87d090).readPointer().readU32();
const stdString = (s) => (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
let q = 0;
const seen = {};
let pending = 0;

Interceptor.attach(ptr(0x57df70), {
  onEnter() {
    q++;
    if (pending > 0) emit({ ev: 'pmq', q, now: now() });
  },
});

Interceptor.attach(ptr(0x5890b0), {
  onEnter() { this.o = this.context.ecx; },
  onLeave() {
    const p = this.o.add(0x1c).readFloat();
    if (p >= 1) emit({ ev: 'sdone', q, now: now(), uid: stdString(this.o.add(0x24)), ct: this.o.add(0x40).readU32(), p });
  },
});

Interceptor.attach(ptr(0x57bd50), {
  onEnter() { this.r = this.context.ecx; },
  onLeave(ret) {
    const uid = stdString(this.r.add(0x40));
    const r = ret.toInt32() & 0xff;
    const s = seen[uid] || (seen[uid] = { f: false, t: false });
    if ((r && s.t) || (!r && s.f)) return;
    if (r) { s.t = true; pending = Math.max(0, pending - 1); } else { s.f = true; pending++; }
    emit({ ev: 'isdone', q, now: now(), uid, ct: this.r.add(0x34).readU32(), ty: this.r.add(0xc).readU32(), r });
  },
});
