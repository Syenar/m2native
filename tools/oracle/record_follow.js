// Record FollowPath steps (Majesty2.exe 0x4baa50) once a map runs.
//
// Each line of <tmp>/m2oracle-<pid>-follow.jsonl is one step:
//   {t, h, dt, v, n:[x,y,z], fwd:[x,y], side:[x,y], pos0:[x,y,z], off0:[x,y],
//    c0:[seg,t,dist,total], d, P:[x,y], tan:[x,y], turn,
//    c1, pos1, fwd1, off1, rc, segs?}
// h is the path handle (this), c0/c1 its controller (+0x44) before/after,
// v the mover's current speed (arg 2 +0x1c), n the land normal (0x4baac2),
// d the MoveToEnd argument (0x4bab00), P/tan the path point and tangent and
// turn the heading change (0x4bab52, 0x4bab96). segs (as in record_curve.js)
// is included whenever the handle's path (or a trajectory in it) changed
// since its last step.
// Only reads memory.
'use strict';
const MAX = 30000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-follow.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const LINE_VT = scene.add(0x1265b0), ARC_VT = scene.add(0x1265cc);
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const fl = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readFloat()); return a; };
const u32s = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
const ctl = (c) => [c.readU32(), c.add(4).readFloat(), c.add(8).readFloat(), c.add(0xc).readFloat()];
let n = 0, cur = null, buf = [];
const lastKey = new Map();

function segs(p) {
  const map = p.add(4).readPointer(), msz = p.add(8).readU32(), off = p.add(0xc).readU32(), size = p.add(0x10).readU32();
  const s = [], key = [p.toString(), size];
  for (let i = 0; i < size; i++) {
    let k = off + i; if (k >= msz) k -= msz;
    const e = map.add(4 * k).readPointer(), tr = e.add(4).readPointer(), vt = tr.readPointer();
    key.push(tr.toString(), u32s(tr, 10).join(':'));
    s.push({ flags: e.add(0xc).readU32(), toStop: e.add(8).readFloat(), arc: vt.equals(ARC_VT), line: vt.equals(LINE_VT), traj: u32s(tr, 10) });
  }
  return [key.join(','), s];
}

Interceptor.attach(ptr(0x4baa50), {
  onEnter(a) {
    if (n >= MAX) { cur = null; return; }
    try {
      const h = this.context.ecx, e = a[0], m = a[1];
      cur = { t: n++, h: h.toString(), dt: delta.readFloat(), v: m.add(0x1c).readFloat(), fwd: fl(e.add(0x30), 2), side: fl(e.add(0x3c), 2),
        pos0: fl(e.add(0x54), 3), off0: fl(h.add(0x58), 2), c0: ctl(h.add(0x44)) };
      const [key, s] = segs(h.add(0x54).readPointer());
      if (lastKey.get(cur.h) !== key) { lastKey.set(cur.h, key); cur.segs = s; }
      this.h = h; this.e = e;
    } catch (err) { cur = null; }
  },
  onLeave() {
    if (!cur) return;
    try {
      const h = this.h, e = this.e;
      cur.c1 = ctl(h.add(0x44)); cur.pos1 = fl(e.add(0x54), 3); cur.fwd1 = fl(e.add(0x30), 3); cur.off1 = fl(h.add(0x58), 2); cur.rc = h.add(0x88).readU32();
    } catch (err) { cur.err = String(err); }
    buf.push(JSON.stringify(cur));
    cur = null;
  },
});
Interceptor.attach(ptr(0x4baac2), function () { if (cur) try { cur.n = fl(this.context.eax, 3); } catch (e) {} });
Interceptor.attach(ptr(0x4bab00), function () { if (cur) try { cur.d = this.context.esp.readFloat(); } catch (e) {} });
Interceptor.attach(ptr(0x4bab52), function () {
  if (cur) try { const s = this.context.esp; cur.P = fl(s.add(0x14), 3); cur.tan = fl(s.add(0x20), 2); } catch (e) {}
});
Interceptor.attach(ptr(0x4bab96), function () { if (cur) try { cur.turn = this.context.esp.add(0x10).readFloat(); } catch (e) {} });

setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 2000);
