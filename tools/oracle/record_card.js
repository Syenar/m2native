// Follow event 0x6ad0e2 (selection -> card) through the interface handler
// 0x625060 (REA procedure_assembly 0x6256ee..0x6257ae) and log which gate
// stops it, in <tmp>/m2oracle-<pid>-card.jsonl:
//   * 0x5747b0 (mode manager DAT_00a12960, arg = mode): true drops the event
//     (GameWorkspace DAT_00acfc34 +0xd1 set, or a mode count with
//     0x628860()+100 <= 0);
//   * 0x463ef0(4) on GameWindow+0x48: true routes to 0x4619c0 (a no-op);
//   * 0x463ef0(2): true drops it; item type 0x100 drops it;
//   * else 0x623b10(item, type, mode==2, item.entity != +0xb0, 1), which
//     fills the info panel (0x5d8690) and opens it (0x622d40).
'use strict';
const out = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-card.jsonl', 'w');
const put = (o) => { out.write(JSON.stringify(o) + '\n'); out.flush(); };
let inside = false;
const ws = () => { try { const w = ptr(0xacfc34).readPointer(); return w.isNull() ? null : { d0: w.add(0xd0).readU8(), d1: w.add(0xd1).readU8() }; } catch (e) { return null; } };
// 0x625701: first instruction of the 0x6ad0e2 branch (ESI = the eEvent).
Interceptor.attach(ptr(0x625701), function () { inside = true; put({ at: '6ad0e2', ws: ws() }); });
Interceptor.attach(ptr(0x5747b0), { onEnter(a) { this.on = inside; this.mode = a[0].toInt32(); }, onLeave(r) { if (this.on) put({ at: '5747b0', mode: this.mode, blocked: r.toInt32() & 0xff }); } });
Interceptor.attach(ptr(0x463ef0), { onEnter(a) { this.on = inside; this.k = a[0].toInt32(); }, onLeave(r) { if (this.on) put({ at: '463ef0', state: this.k, active: r.toInt32() & 0xff }); } });
Interceptor.attach(ptr(0x623b10), {
  onEnter(a) {
    const it = a[0];
    let item = null;
    try { item = { kind: it.readU32(), type: it.add(4).readU32(), ok: it.add(8).readU8(), c: it.add(0xc).readU32(), entity: it.add(0x10).readPointer().toString() }; } catch (e) {}
    put({ at: '623b10', from0x6ad0e2: inside, item, args: [1, 2, 3, 4].map((i) => a[i].toInt32()) });
    inside = false;
  },
});
Interceptor.attach(ptr(0x5d8690), { onEnter(a) { put({ at: '5d8690', type: a[1].toInt32() }); } });
Interceptor.attach(ptr(0x622d40), { onEnter(a) { put({ at: '622d40', type: a[0].toInt32(), b: a[1].toInt32() }); } });
// Leave the flag only for the event that set it.
Interceptor.attach(ptr(0x625060), { onLeave() { inside = false; } });
