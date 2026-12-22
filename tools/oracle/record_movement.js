// Record FootMover ticks (0x4ebb90) and combat hits once a map runs.
//
// Each line of <tmp>/m2oracle-<pid>-movement2.jsonl is one tick of one mover:
//   {t, m, o, a0, dt, before:[x,y,z], after:[x,y,z], speeds:[w,r,s], speed,
//    mode, angleSpeed, rMin, R, step, moving}
// t is the tick index, m the FootMover, o its owner entity (+0x14), a0 the
// first stack argument raw, dt the quant length in seconds (gembase
// eQuantImpl::delta); positions are owner+0x54..+0x5c. Fields are
// read before the tick except `after` and `moving` (+0x90, after).
//
// Combat lines in <tmp>/m2oracle-<pid>-combat.jsonl: ComputeHit (0x4d2730) entry
// arguments and result, and Health::SetValue (0x56d260) calls.
'use strict';
const MAX = 50000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const mv = new File(dir + '/m2oracle-' + Process.id + '-movement2.jsonl', 'w');
const cb = new File(dir + '/m2oracle-' + Process.id + '-combat.jsonl', 'w');
let n = 0, hits = 0, buf = [], cbuf = [];
const dumped = new Set();
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const v3 = (p) => [p.readFloat(), p.add(4).readFloat(), p.add(8).readFloat()];

Interceptor.attach(ptr(0x4ebb90), {
  onEnter(a) {
    if (n >= MAX) return;
    const m = this.context.ecx;
    try {
      const o = m.add(0x14).readPointer();
      this.rec = {
        t: n++, m: m.toString(), o: o.toString(), a0: a[0].toString(), dt: delta.readFloat(),
        speeds: v3(m.add(0x58)),
        before: v3(o.add(0x54)),
        speed: m.add(0x74).readFloat(), mode: m.add(0x78).readU32(),
        angleSpeed: m.add(0x64).readFloat(), rMin: m.add(0x68).readFloat(), R: m.add(0x6c).readFloat(), step: m.add(0x70).readFloat(),
      };
      this.o = o; this.m = m;
    } catch (e) { this.rec = null; }
  },
  onLeave() {
    if (!this.rec) return;
    try { this.rec.after = v3(this.o.add(0x54)); this.rec.moving = this.m.add(0x90).readU8(); } catch (e) {}
    buf.push(JSON.stringify(this.rec));
  },
});

// ComputeHit (cdecl) writes its result into the hit record passed as the
// sixth argument: +0xb4 experience, +0xb8 damage, +0xbc the third float,
// +0xc0 an int (0x4d2919..0x4d2935). Arguments are logged raw and as floats.
Interceptor.attach(ptr(0x4d2730), {
  onEnter(a) {
    this.args = [0, 1, 2, 3, 4, 5].map((i) => a[i].toString());
    this.fargs = [0, 1, 2, 3, 4, 5].map((i) => new Float32Array(new Uint32Array([a[i].toUInt32()]).buffer)[0]);
    this.ecx = this.context.ecx.toString();
    this.out = a[5];
    // The first hits of each attacker/target pair: dump both argument
    // objects as floats so their RPG blocks can be mapped.
    const key = this.args[0] + '/' + this.args[1];
    if (!dumped.has(key) && dumped.size < 20) {
      dumped.add(key);
      try { cbuf.push(JSON.stringify({ k: 'objs', a0: this.args[0], a1: this.args[1], f0: Array.from(new Float32Array(a[0].readByteArray(0x200))), f1: Array.from(new Float32Array(a[1].readByteArray(0x200))) })); } catch (e) {}
    }
  },
  onLeave(r) {
    hits++;
    let res = null;
    try { const o = this.out; res = { exp: o.add(0xb4).readFloat(), dmg: o.add(0xb8).readFloat(), f3: o.add(0xbc).readFloat(), i4: o.add(0xc0).readS32() }; } catch (e) {}
    cbuf.push(JSON.stringify({ k: 'hit', args: this.args, fargs: this.fargs, res }));
  },
});
Interceptor.attach(ptr(0x56d260), {
  onEnter(a) { cbuf.push(JSON.stringify({ k: 'health', ecx: this.context.ecx.toString(), a0: a[0].toString(), f0: (() => { try { return a[0].toUInt32() ? new Float32Array(new Uint32Array([a[0].toUInt32()]).buffer)[0] : 0; } catch (e) { return null; } })() })); },
});

setInterval(() => {
  if (buf.length) { mv.write(buf.join('\n') + '\n'); mv.flush(); buf = []; }
  if (cbuf.length) { cb.write(cbuf.join('\n') + '\n'); cb.flush(); cbuf = []; }
}, 1000);
