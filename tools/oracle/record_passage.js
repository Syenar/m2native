// Record passage cost along a trajectory (scene.dll xPather::PassageCost
// (eHandle, xTrajectory::eBasic, t0, t1, eBlockage*) 0x100ef890, with its
// eAreaCostIntegrator step 0x100eec10 and area sum 0x100eeb30).
//
// Load once a mission is running. Writes <tmp>/m2oracle-<pid>-passage.jsonl:
//   first line {kind:"heightmap", spacing, off, w, h, K, cells} as in
//     record_cost.js,
//   then per call {kind:"passage", traj:{kind:'line'|'arc', raw:[10 u32]},
//     t0, t1, rng:[state,count], a:[16], b:[16],
//     samples:[{t, p:[x,y], terrain, areas:[running f32 sums], acc}],
//     rngAfter:[state,count]}
// floats as raw u32 bits. terrain is the f32 the step stores (0x100eec31),
// areas the running sums of xPather::PassageCost over the met areas
// (0x100eeb79), acc the running total (0x100ef9d4). Stops after MAX calls.
// Only reads memory.
'use strict';
const MAX = 3000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-passage.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const heightmap = new NativeFunction(scene.add(0xa5080), 'pointer', []);
const rngVar = Process.getModuleByName('gembase.dll').getExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A');
const LINE_VT = scene.add(0x1265b0), ARC_VT = scene.add(0x1265cc);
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

Interceptor.attach(scene.add(0xef890), {
  onEnter() {
    if (count >= MAX) return;
    if (!dumped) dumpHeightmap();
    const sp = this.context.esp;
    const handle = sp.add(4).readPointer(), tr = sp.add(8).readPointer();
    const prof = handle.add(4).readPointer(), vt = tr.readPointer();
    const rng = rngVar.readPointer();
    this.rec = {
      kind: 'passage', traj: { kind: vt.equals(LINE_VT) ? 'line' : vt.equals(ARC_VT) ? 'arc' : vt.sub(scene).toString(), raw: us(tr, 10) },
      t0: u(sp.add(0xc)), t1: u(sp.add(0x10)), rng: [u(rng), u(rng.add(4))], a: us(prof.add(0xa0), 16), b: us(prof.add(0x60), 16), samples: [],
    };
    cur[this.threadId] = this.rec;
  },
  onLeave() {
    if (!this.rec) return;
    delete cur[this.threadId];
    const rng = rngVar.readPointer();
    this.rec.rngAfter = [u(rng), u(rng.add(4))];
    out.write(JSON.stringify(this.rec) + '\n');
    if (++count % 100 === 0 || count === MAX) out.flush();
  },
});
// After the sample's position call: t at [esp+0x1c], position at [esp+0x10].
Interceptor.attach(scene.add(0xef9c2), function () {
  const r = cur[this.threadId];
  if (!r) return;
  const sp = this.context.esp;
  r.samples.push({ t: u(sp.add(0x1c)), p: us(sp.add(0x10), 2), terrain: null, areas: [], acc: null });
});
Interceptor.attach(scene.add(0xeec35), function () {
  const r = cur[this.threadId];
  if (!r || !r.samples.length) return;
  r.samples[r.samples.length - 1].terrain = u(this.context.esp.add(8));
});
Interceptor.attach(scene.add(0xeeb7d), function () {
  const r = cur[this.threadId];
  if (!r || !r.samples.length) return;
  r.samples[r.samples.length - 1].areas.push(u(this.context.esp.add(0xc)));
});
Interceptor.attach(scene.add(0xef9d8), function () {
  const r = cur[this.threadId];
  if (!r || !r.samples.length) return;
  r.samples[r.samples.length - 1].acc = u(this.context.esp.add(4));
});
