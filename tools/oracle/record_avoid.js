// Record avoidance calls (0x41f760) once a map runs.
//
// Each line of <tmp>/m2oracle-<pid>-avoid.jsonl is one call:
//   {t, e, rs, dt, old:[x,y], new:[x,y], off0:[x,y], off1:[x,y],
//    nb:[{e, pos:[x,y], r, moving}], pushed:[{e, pos:[x,y,z]}]}
// e is the moving entity, rs its profile radius (read at 0x41f799), dt the
// quant length (gembase eQuantImpl::delta), off0/off1 the offset before and
// after. nb lists every neighbour that passed the avoid-flag test, in query
// order, read at the avoid-flag test (0x41f8e1): its owner entity,
// position (+0x54), profile radius (0x4213d0: profile+4, else the default at
// 0x882e2c) and moving flag (FootMover +0x90). pushed lists SetPlacement
// calls made on neighbours (0x41fb84).
//
// Only reads memory; no game functions are called.
'use strict';
const MAX = 20000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-avoid.jsonl', 'w');
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const DEFAULT_R = ptr(0x882e2c).readFloat();
const v2 = (p) => [p.readFloat(), p.add(4).readFloat()];
let n = 0, cur = null, buf = [];

Interceptor.attach(ptr(0x41f760), {
  onEnter(a) {
    if (n >= MAX) { cur = null; return; }
    try {
      cur = { t: n++, e: a[0].toString(), dt: delta.readFloat(), old: v2(a[2]), new: v2(a[3]), off0: v2(a[4]), nb: [], pushed: [] };
      this.off = a[4];
    } catch (e) { cur = null; }
  },
  onLeave() {
    if (!cur) return;
    try { cur.off1 = v2(this.off); } catch (e) {}
    buf.push(JSON.stringify(cur));
    cur = null;
    if (buf.length >= 200) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; }
  },
});

Interceptor.attach(ptr(0x41f799), function () {
  if (cur) try { cur.rs = this.context.ecx.add(4).readFloat(); } catch (e) {}
});

// 0x41f8f6 (call eax) is too short to hook; 0x41f8e1 is the avoid-flag
// test itself (cmp byte [edi+0x20], 0), so apply it here.
Interceptor.attach(ptr(0x41f8e1), function () {
  if (!cur) return;
  try {
    const mv = this.context.edi;
    if (mv.add(0x20).readU8() === 0) return;
    const o = this.context.ebx.add(8).readPointer();
    const prof = mv.add(0x1c).readPointer();
    cur.nb.push({ e: o.toString(), pos: v2(o.add(0x54)), r: prof.isNull() ? DEFAULT_R : prof.add(4).readFloat(), moving: mv.add(0x90).readU8() });
  } catch (e) {}
});

Interceptor.attach(ptr(0x41fb84), function () {
  if (!cur) return;
  try {
    const p = this.context.esp.readPointer();
    cur.pushed.push({ e: this.context.ecx.toString(), pos: [p.readFloat(), p.add(4).readFloat(), p.add(8).readFloat()] });
  } catch (e) {}
});

setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 2000);
