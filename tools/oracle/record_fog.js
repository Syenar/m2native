// Record fog of war explores (Majesty2.exe M2Fogmap explore 0x4d14a0, called
// by FogVisor explore 0x59b090 with the owner's position and multi * radius).
//
// Load once a mission is running (after unpause.js). Writes to
// <tmp>/m2oracle-<pid>-fog.jsonl one line per call:
//   {map:"<fogmap address>", pos:[x,y] bits, r: bits, bounds:[4 floats at
//    +0x40428] bits, init: byte at +0x40420, win:[x0,x1,y0,y1] (cells, end
//    exclusive), blocks:[before hex u32 x256 at +0x40008, after],
//    cells:[before, after] (window bytes, x-major, one bit per cell packed
//    LSB first, as hex), odd: count of window bytes not 0 or 1}
// The window is the explore range widened by 2 cells, so every cell the
// call can touch is in it. Stops after MAX calls. Only reads memory.
'use strict';
const MAX = 3000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-fog.jsonl', 'w');
const exe = Process.getModuleByName('Majesty2.exe').base;
const at = (va) => exe.add(va - 0x400000);
const N = 512;
let count = 0;

const hex32 = (v) => ('0000000' + (v >>> 0).toString(16)).slice(-8);
function blocks(m) {
  const a = [];
  for (let i = 0; i < 256; i++) a.push(hex32(m.add(0x40008 + 4 * i).readU32()));
  return a.join('');
}
function cells(m, w) {
  const bits = [];
  let acc = 0, n = 0, odd = 0;
  for (let ix = w[0]; ix < w[1]; ix++) {
    const row = new Uint8Array(m.add(8 + ix * N + w[2]).readByteArray(w[3] - w[2]));
    for (const b of row) {
      if (b > 1) odd++;
      if (b) acc |= 1 << n;
      if (++n === 8) { bits.push(('0' + acc.toString(16)).slice(-2)); acc = 0; n = 0; }
    }
  }
  if (n) bits.push(('0' + acc.toString(16)).slice(-2));
  return [bits.join(''), odd];
}
function cell(v, lo, hi) {
  const c = Math.trunc((v - lo) / (hi - lo) * N);
  return Number.isFinite(c) ? c : 0;
}
const clamp = (v) => Math.max(0, Math.min(N, v));

Interceptor.attach(at(0x4d14a0), {
  onEnter(args) {
    if (count >= MAX) return;
    const m = this.context.ecx, p = args[0];
    const rb = this.context.esp.add(8).readU32();
    const r = this.context.esp.add(8).readFloat();
    const x = p.readFloat(), y = p.add(4).readFloat();
    const b = [0, 1, 2, 3].map((i) => m.add(0x40428 + 4 * i).readFloat());
    const w = [clamp(cell(x - r, b[0], b[2]) - 2), clamp(cell(x + r, b[0], b[2]) + 2), clamp(cell(y - r, b[1], b[3]) - 2), clamp(cell(y + r, b[1], b[3]) + 2)];
    if (!(w[0] < w[1] && w[2] < w[3])) return;
    const [c0, o0] = cells(m, w);
    this.rec = {
      map: m.toString(),
      pos: [p.readU32(), p.add(4).readU32()],
      r: rb,
      bounds: [0, 1, 2, 3].map((i) => m.add(0x40428 + 4 * i).readU32()),
      init: m.add(0x40420).readU8(),
      win: w,
      blocks: [blocks(m)],
      cells: [c0],
      odd: o0,
    };
    this.m = m;
  },
  onLeave() {
    if (!this.rec) return;
    const [c1, o1] = cells(this.m, this.rec.win);
    this.rec.blocks.push(blocks(this.m));
    this.rec.cells.push(c1);
    this.rec.odd += o1;
    out.write(JSON.stringify(this.rec) + '\n');
    if (++count % 50 === 0 || count === MAX) out.flush();
    if (count === MAX) send({ fog: 'done', count });
  },
});
send({ fog: 'loaded' });
