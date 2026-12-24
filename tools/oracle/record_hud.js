// Record the micropayment content filter of the castle / build menus
// (docs/gaps.md "Commodity version and mission filters"): every call of
// 0x484ae0(name, type) (ecx = the content table, entries of 0x40 bytes in
// blocks of 0x804 per type) with its result, and inside it the shop state
// 0x7f56a0 returns (thiscall, ecx +8 enabled flag, +4 the shop map; 8 when
// off) and 0x485320. Load in GameStateLevel and open a building menu
// (select the castle). Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-hud.jsonl:
//   {ev:"filter", name, type, ret, state, s320}
//   {ev:"state", ecx, on, ret}   0x7f56a0 outside a filter call
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-hud.jsonl', 'w');
let buf = [], n = 0;
const log = (o) => { if (n++ < 20000) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const cur = {};
Interceptor.attach(ptr(0x484ae0), {
  onEnter(a) {
    this.rec = { ev: 'filter', name: stdString(a[0]), type: a[1].toInt32(), state: null, s320: null };
    cur[this.threadId] = this.rec;
  },
  onLeave(r) { this.rec.ret = r.toInt32() & 0xff; delete cur[this.threadId]; log(this.rec); },
});
Interceptor.attach(ptr(0x7f56a0), {
  onEnter() { this.ecx = this.context.ecx; },
  onLeave(r) {
    const c = cur[this.threadId];
    if (c) { c.state = r.toInt32(); return; }
    let on = null;
    try { on = this.ecx.add(8).readU8(); } catch (e) {}
    if (n < 2000) log({ ev: 'state', ecx: this.ecx.toString(), on, ret: r.toInt32() });
  },
});
Interceptor.attach(ptr(0x485320), {
  onLeave(r) { const c = cur[this.threadId]; if (c) c.s320 = r.toInt32() & 0xff; },
});
send({ hud: true });
