// Record the building health-percent hook 0x542f80 (docs/gameplay.md
// section 8.4 item 3): the flying-piece direction it draws or normalises.
// Load once a mission is in GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-buildings.jsonl, one object per line; floats
// are raw u32 bits:
//   {ev:"consts", k:[3], scale}
//       Vec3::K (what a too-short vector becomes) and the piece scale
//       (f32 at 0x8974d0)
//   {ev:"hp", ext, arg, c0, vin:[3], dir:[3], drop, vout:[3],
//    rng0:[state, counter], rng1:[state, counter]}
//       ext = the extender (ecx), arg = the f32 percent argument, c0 =
//       ext+0xc0 before the call, vin = the vector argument on entry, dir =
//       the normalised direction (at 0x543194, before the cosmetic scale),
//       drop = the f32 local st(c0 - arg), vout = the vector on exit,
//       rng0 / rng1 = the synced generator on entry and exit
'use strict';
const MAX = 100000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-buildings.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const v3 = (p) => [u(p), u(p.add(4)), u(p.add(8))];
const rng = () => { const r = ptr(0x87d0d0).readPointer().readPointer(); return [u(r), u(r.add(4))]; };
emit({ ev: 'consts', k: v3(ptr(0x87d1b4).readPointer()), scale: u(ptr(0x8974d0)) });
const cur = {};
Interceptor.attach(ptr(0x542f80), {
  onEnter(a) {
    const sp = this.context.esp;
    this.vec = sp.add(8).readPointer();
    this.rec = { ev: 'hp', ext: this.context.ecx.toString(), arg: u(sp.add(4)), c0: u(this.context.ecx.add(0xc0)), vin: v3(this.vec), rng0: rng() };
    cur[this.threadId] = this.rec;
  },
  onLeave() {
    const r = this.rec;
    delete cur[this.threadId];
    r.vout = v3(this.vec);
    r.rng1 = rng();
    emit(r);
  },
});
// fld dword [esp+4] (the drop); [edi] holds the normalised direction.
Interceptor.attach(ptr(0x543194), function () {
  const r = cur[this.threadId];
  if (!r) return;
  r.dir = v3(this.context.edi);
  r.drop = u(this.context.esp.add(4));
});
send({ record_buildings: true });
