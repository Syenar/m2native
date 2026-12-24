// Record the UI transition writer 0x7b8e10 (REA decompile-all of
// Majesty2.exe): thiscall on a component, one stack argument (passed to
// 0x7ba460; the step value). It reads the transition's type string ("FADE"
// or empty: alpha at +0x1858; "SCROLL_LEFT", "SCROLL_RIGHT", ...) and sets
// the component's rect properties through 0x77e610(property id, &value, 0)
// with the property ids held in DAT_00a0d50c.. DAT_00a0d534. This logs, as
// JSON lines in <tmp>/m2oracle-<pid>-scroll.jsonl:
//   {ev:"step", t, comp, arg (u32 and f32), reverse (comp+0x1815)}
//   {ev:"set", t, comp, prop, id (which DAT_00a0d5xx it matches), v (int at
//    value+4), f (float at value+0xc)}
// Load it at the main menu before opening MENU_SINGLE.
'use strict';
const DIR = Process.getTmpDir ? Process.getTmpDir() : '.';
const f = new File(DIR + '/m2oracle-' + Process.id + '-scroll.jsonl', 'w');
const t0 = Date.now();
const ids = {};
for (let a = 0xa0d500; a <= 0xa0d540; a += 4) {
  try { ids[ptr(a).readU32()] = '0x' + a.toString(16); } catch (e) {}
}
f.write(JSON.stringify({ ev: 'ids', ids }) + '\n');
let depth = 0;
let n = 0;
const log = (o) => { if (n++ < 20000) { o.t = Date.now() - t0; f.write(JSON.stringify(o) + '\n'); f.flush(); } };
Interceptor.attach(ptr(0x7b8e10), {
  onEnter() {
    depth++;
    const comp = this.context.ecx;
    const a = this.context.esp.add(4);
    let reverse = null;
    try { reverse = comp.add(0x1815).readU8(); } catch (e) {}
    log({ ev: 'step', comp: comp.toString(), arg: a.readU32(), argf: a.readFloat(), reverse });
  },
  onLeave() { depth--; },
});
Interceptor.attach(ptr(0x77e610), {
  onEnter() {
    if (depth <= 0) return;
    const sp = this.context.esp;
    const prop = sp.add(4).readU32();
    const val = sp.add(8).readPointer();
    let v = null, fl = null;
    try { v = val.add(4).readS32(); fl = val.add(0xc).readFloat(); } catch (e) {}
    log({ ev: 'set', comp: this.context.ecx.toString(), prop, id: ids[prop] || null, v, f: fl });
  },
});
// 0x7b9500 (REA decompile-all) starts a transition: arg 1 is its type
// string (FADE / SCROLL_LEFT / RIGHT / TOP / BOTTOM), arg 2 a byte (show or
// hide), and it leaves the start offset at component +0x18a4.
const str = (s) => { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; } };
Interceptor.attach(ptr(0x7b9500), {
  onEnter(a) { this.c = this.context.ecx; log({ ev: 'start', comp: this.c.toString(), type: str(a[0]), show: a[1].toInt32() & 0xff, arg3: a[2].toInt32() }); },
  onLeave() { try { log({ ev: 'started', comp: this.c.toString(), offset: this.c.add(0x18a4).readS32() }); } catch (e) {} },
});
