// Record path curves built by FootMover locomotion (exe 0x4bc330 calls
// scene.dll eCurveBuilder: BuildRotors, CleanRotors, CheckPassability, then
// ePath::Create and ePath::Build).
//
// Each line of <tmp>/m2oracle-<pid>-curve.jsonl is one curve:
//   {t, pts:[[x,y]...], rmin, R, step, start:[x,y]|null, end:[x,y]|null,
//    built, clean, final: rotors as 15 raw u32 each (0x3c bytes),
//    segs:[{flags, toStop, kind:'line'|'arc'|vtable, traj: 10 raw u32}]}
// built is after BuildRotors, clean on entry to CheckPassability (after
// CleanRotors), final after CheckPassability. segs is the locomotion path
// after ePath::Build (deque of eTask {vtable, traj*, toStop, flags}).
// Only reads memory.
'use strict';
const MAX = 3000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-curve.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const at = (rva) => scene.add(rva);
const LINE_VT = at(0x1265b0), ARC_VT = at(0x1265cc);
const v2 = (p) => [p.readFloat(), p.add(4).readFloat()];
const u32s = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
let n = 0, cur = null, buf = [];

function rotors(b) {
  const beg = b.add(4).readPointer(), end = b.add(8).readPointer();
  const r = [];
  if (beg.isNull()) return r;
  for (let p = beg; p.compare(end) < 0; p = p.add(0x3c)) r.push(u32s(p, 15));
  return r;
}

Interceptor.attach(at(0x105be0), {
  onEnter() {
    if (n >= MAX) { cur = null; return; }
    const b = this.context.ecx;
    try {
      const v = b.add(0x10).readPointer();
      const beg = v.add(4).readPointer(), end = v.add(8).readPointer();
      const pts = [];
      for (let p = beg; p.compare(end) < 0; p = p.add(8)) pts.push(v2(p));
      cur = { t: n++, b: b.toString(), pts, rmin: b.add(0x14).readFloat(), R: b.add(0x18).readFloat(), step: b.add(0x1c).readFloat(),
        start: b.add(0x20).readU8() ? v2(b.add(0x24)) : null, end: b.add(0x2c).readU8() ? v2(b.add(0x30)) : null };
      this.b = b;
    } catch (e) { cur = null; }
  },
  onLeave() { if (cur) try { cur.built = rotors(this.b); } catch (e) {} },
});

Interceptor.attach(at(0x106030), {
  onEnter() { this.b = this.context.ecx; if (cur && cur.b === this.b.toString()) try { cur.clean = rotors(this.b); } catch (e) {} },
  onLeave() { if (cur && cur.b === this.b.toString()) try { cur.final = rotors(this.b); } catch (e) {} },
});

Interceptor.attach(at(0x1068a0), {
  onEnter() { this.p = this.context.ecx; },
  onLeave() {
    if (!cur || !cur.final) return;
    try {
      const p = this.p, map = p.add(4).readPointer(), msz = p.add(8).readU32(), off = p.add(0xc).readU32(), size = p.add(0x10).readU32();
      cur.segs = [];
      for (let i = 0; i < size; i++) {
        let k = off + i; if (k >= msz) k -= msz;
        const e = map.add(4 * k).readPointer();
        const tr = e.add(4).readPointer();
        const vt = tr.readPointer();
        cur.segs.push({ flags: e.add(0xc).readU32(), toStop: e.add(8).readFloat(),
          kind: vt.equals(LINE_VT) ? 'line' : vt.equals(ARC_VT) ? 'arc' : vt.sub(scene).toString(), traj: u32s(tr, 10) });
      }
    } catch (e) { cur.err = String(e); }
    buf.push(JSON.stringify(cur));
    cur = null;
  },
});

setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 2000);
