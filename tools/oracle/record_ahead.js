// Record passage cost ahead along a locomotion path (scene.dll
// xPather::PassageCost(eHandle, xLocomotion::eController, d, float*,
// eBlockage*) 0x100efa40 with its eAreaCostIntegrator step 0x100eec10).
//
// Load once a mission is running. Writes <tmp>/m2oracle-<pid>-ahead.jsonl:
//   first line {kind:"heightmap", ...} as in record_cost.js,
//   then per call {kind:"ahead", c:[seg, t, dist, total], d, rng, a, b,
//     segs:[{flags, toStop, kind:'line'|'arc'|vtable, traj:[10 u32]}],
//     samples:[{c:[seg,t,dist,total], rem, p, terrain, areas, acc}],
//     used, rngAfter}
// floats as raw u32 bits. Stops after MAX calls. Only reads memory.
'use strict';
const MAX = 3000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-ahead.jsonl', 'w');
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
function segs(p) {
  const map = p.add(4).readPointer(), msz = p.add(8).readU32(), off = p.add(0xc).readU32(), size = p.add(0x10).readU32();
  const r = [];
  for (let i = 0; i < size; i++) {
    let k = off + i; if (k >= msz) k -= msz;
    const e = map.add(4 * k).readPointer(), tr = e.add(4).readPointer(), vt = tr.readPointer();
    r.push({ flags: e.add(0xc).readU32(), toStop: e.add(8).readU32(), kind: vt.equals(LINE_VT) ? 'line' : vt.equals(ARC_VT) ? 'arc' : vt.sub(scene).toString(), traj: us(tr, 10) });
  }
  return r;
}

Interceptor.attach(scene.add(0xefa40), {
  onEnter() {
    if (count >= MAX) return;
    if (!dumped) dumpHeightmap();
    const sp = this.context.esp;
    const handle = sp.add(4).readPointer(), c = sp.add(8).readPointer();
    const prof = handle.add(4).readPointer(), rng = rngVar.readPointer();
    this.used = sp.add(0x10).readPointer();
    this.rec = { kind: 'ahead', c: us(c, 4), d: u(sp.add(0xc)), rng: [u(rng), u(rng.add(4))], a: us(prof.add(0xa0), 16), b: us(prof.add(0x60), 16), segs: segs(c.add(0x10).readPointer()), samples: [] };
    cur[this.threadId] = this.rec;
  },
  onLeave() {
    if (!this.rec) return;
    delete cur[this.threadId];
    const rng = rngVar.readPointer();
    this.rec.used = this.used.isNull() ? null : u(this.used);
    this.rec.rngAfter = [u(rng), u(rng.add(4))];
    out.write(JSON.stringify(this.rec) + '\n');
    if (++count % 100 === 0 || count === MAX) out.flush();
  },
});
// After the sample's position call: controller copy at [esp+0x10], budget
// left at [esp+4], position at [esp+0x24].
Interceptor.attach(scene.add(0xefbc7), function () {
  const r = cur[this.threadId];
  if (!r) return;
  const sp = this.context.esp;
  r.samples.push({ c: us(sp.add(0x10), 4), rem: u(sp.add(4)), p: us(sp.add(0x24), 2), terrain: null, areas: [], acc: null });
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
Interceptor.attach(scene.add(0xefbdb), function () {
  const r = cur[this.threadId];
  if (!r || !r.samples.length) return;
  r.samples[r.samples.length - 1].acc = u(this.context.esp);
});
