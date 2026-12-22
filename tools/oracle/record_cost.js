// Record terrain cost evaluation (scene.dll xPather::eLinearPath::EvaluateCost
// 0x100ef550 and its eAccurateCostIntegrator walk 0x100ee5a0).
//
// Load once a mission is running. Writes to <tmp>/m2oracle-<pid>-cost.jsonl:
//   first line {kind:"heightmap", spacing, off:[x,y], w, h, K, cells:"<hex
//     u16 per cell, the word at +2 of each 4-byte cell>"},
//   then per EvaluateCost call {kind:"eval", from:[x,y], to:[x,y], clip,
//     a:[16 floats at profile+0xa0], b:[16 at profile+0x60], blockage,
//     steps:[[px,py,accBefore,accAfter]...]}
// floats as raw u32 bits. Stops after MAX calls. Only reads memory.
'use strict';
const MAX = 4000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-cost.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const heightmap = new NativeFunction(scene.add(0xa5080), 'pointer', []);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
let dumped = false, count = 0;
const cur = {};

function dumpHeightmap() {
  const hm = heightmap();
  const lod = hm.add(0x40).readPointer().readPointer();
  const w = lod.add(0x10).readS32(), h = lod.add(0x14).readS32();
  const data = lod.add(8).readPointer();
  const parts = [];
  for (let i = 0; i < w * h; i++) parts.push(('000' + data.add(i * 4 + 2).readU16().toString(16)).slice(-4));
  out.write(JSON.stringify({ kind: 'heightmap', spacing: u(lod), off: us(hm.add(0x24), 2), w, h, K: u(scene.add(0x1aed40)), cells: parts.join('') }) + '\n');
  out.flush();
  dumped = true;
}

Interceptor.attach(scene.add(0xef550), {
  onEnter(args) {
    if (count >= MAX) return;
    if (!dumped) dumpHeightmap();
    const lp = this.context.ecx, prof = lp.add(8).readPointer();
    this.rec = { kind: 'eval', from: us(lp.add(0x10), 2), to: us(lp.add(0x18), 2), clip: lp.readU8(), a: us(prof.add(0xa0), 16), b: us(prof.add(0x60), 16), blockage: args[0].isNull() ? 0 : 1, steps: [] };
    cur[this.threadId] = this.rec;
  },
  onLeave() {
    if (!this.rec) return;
    delete cur[this.threadId];
    out.write(JSON.stringify(this.rec) + '\n');
    if (++count % 100 === 0 || count === MAX) out.flush();
  },
});
Interceptor.attach(scene.add(0xef7df), function () {
  const r = cur[this.threadId];
  if (!r) return;
  const sp = this.context.esp, p = sp.readPointer();
  r.steps.push([u(p), u(p.add(4)), u(sp.add(0x1c)), 0]);
});
Interceptor.attach(scene.add(0xef7ec), function () {
  const r = cur[this.threadId];
  if (!r || !r.steps.length) return;
  r.steps[r.steps.length - 1][3] = u(this.context.esp.add(0x18));
});
