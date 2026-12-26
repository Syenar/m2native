// Record path network builds (scene.dll pp_network Build 0x100faee0).
//
// Load before the mission starts. For each network built, writes two lines
// to <tmp>/m2oracle-<pid>-pnet.jsonl, all floats as raw u32 bits:
//   {kind:"in", net, S, origin:[x,y], nx, ny, slots, r, rng:[state,count],
//    obstacles:[{costs, verts:[x,y,...], bbox:[x0,y0,x1,y1], id, flags}],
//    blocks:[{obs:[i...], edges:[[px,py,dx,dy,owner]...]}]}
//      taken when the first block's segments are gathered (0x100f8bc0),
//      i.e. after obstacles and terrain regions are registered;
//   {kind:"out", net, nodes:[{flags, c:[x,y], f:[...], b:[bx,by], p:[...]}],
//    nodeFree:[...], portals:[{a, b, costs, seg:[px,py,dx,dy]}],
//    portalFree:[...], blocks:[{tree:[[a,b,c,neg,pos,parent]...], nodes:[...]}]}
//      taken when Build returns.
//   {kind:"bsp", net, n, c0, c1, calls:[[n, c]...]}
//      one per top-level call of the BSP splitter 0x100ffb10 during a Build
//      (thiscall: tree, segment vector of 0x14-byte entries, from, to [O,
//      REA decompile]): n = to - from segments, c0/c1 the synced counter
//      before and after, and for every call of its recursion the segment
//      count and the counter at entry (4 draws a call of 8 or more, in a
//      loop over its positive side).
// Only reads memory.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-pnet.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const S_PTR = scene.add(0x1b2294);
const rngVar = Process.getModuleByName('gembase.dll').getExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A');
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
function vec(obj, size) { // MSVC vector object: +4 begin, +8 end
  const b = obj.add(4).readPointer(), e = obj.add(8).readPointer();
  if (b.isNull()) return [b, 0];
  return [b, e.sub(b).toUInt32() / size];
}
const seen = new Set();
let inBuild = 0;

function dumpIn(net) {
  const slots = u(net.add(0x5c)), nx = u(net.add(0xdc)), ny = u(net.add(0xe0));
  const rng = rngVar.readPointer();
  const r = { kind: 'in', net: net.toString(), S: u(S_PTR), origin: us(net.add(0x28), 2), nx, ny, slots, r: us(net.add(0x20), 2), rng: [u(rng), u(rng.add(4))], obstacles: [], blocks: [] };
  const [ob, on] = vec(net.add(0xa8), 0x54);
  for (let i = 0; i < on; i++) {
    const o = ob.add(i * 0x54);
    const [vb, vn] = vec(o.add(0x28), 8);
    r.obstacles.push({ costs: us(o.add(8), slots), verts: vn ? us(vb, vn * 2) : [], bbox: us(o.add(0x38), 4), blocks: us(o.add(0x48), 2), id: o.add(0x50).readU16(), flags: o.add(0x52).readU8() });
  }
  const [bb, bn] = vec(net.add(0xcc), 0x40);
  for (let i = 0; i < bn; i++) {
    const b = bb.add(i * 0x40);
    const [obb, obn] = vec(b, 4);
    const [eb, en] = vec(b.add(0x10), 0x14);
    const edges = [];
    for (let k = 0; k < en; k++) edges.push(us(eb.add(k * 0x14), 5));
    r.blocks.push({ obs: obn ? us(obb, obn) : [], edges });
  }
  out.write(JSON.stringify(r) + '\n'); out.flush();
}

function dumpOut(net) {
  const slots = u(net.add(0x5c));
  const r = { kind: 'out', net: net.toString(), nodes: [], portals: [], blocks: [] };
  const [nb, nn] = vec(net.add(0x60), 0x4c);
  for (let i = 0; i < nn; i++) {
    const n = nb.add(i * 0x4c);
    const [pb, pn] = vec(n, 4);
    r.nodes.push({ flags: u(n.add(0x1c)), c: us(n.add(0x24), 2), f: us(n.add(0x2c), slots), b: [n.add(0x20).readS16(), n.add(0x22).readS16()], p: pn ? us(pb, pn) : [] });
  }
  const [fb, fn] = vec(net.add(0x70), 4); r.nodeFree = fn ? us(fb, fn) : [];
  const [qb, qn] = vec(net.add(0x84), 0x38);
  for (let i = 0; i < qn; i++) {
    const q = qb.add(i * 0x38);
    r.portals.push({ a: u(q), b: u(q.add(4)), costs: us(q.add(8), slots), seg: us(q.add(0x28), 4) });
  }
  const [gb, gn] = vec(net.add(0x94), 4); r.portalFree = gn ? us(gb, gn) : [];
  const [bb, bn] = vec(net.add(0xcc), 0x40);
  for (let i = 0; i < bn; i++) {
    const b = bb.add(i * 0x40);
    const [tb, tn] = vec(b.add(0x20), 0x18);
    const tree = [];
    for (let k = 0; k < tn; k++) tree.push(us(tb.add(k * 0x18), 6));
    const [lb, ln] = vec(b.add(0x30), 4);
    r.blocks.push({ tree, nodes: ln ? us(lb, ln) : [] });
  }
  out.write(JSON.stringify(r) + '\n'); out.flush();
}

Interceptor.attach(scene.add(0xf8bc0), {
  onEnter() {
    const net = this.context.ecx;
    if (!inBuild || seen.has(net.toString())) return;
    seen.add(net.toString());
    try { dumpIn(net); } catch (e) { out.write(JSON.stringify({ kind: 'err', where: 'in', e: String(e) }) + '\n'); }
  },
});
const synced = rngVar.add(0x550); // the synced object, as record_loadsteps.js
const counter = () => synced.add(4).readU32();
let depth = 0, bsp = null, curNet = null;
Interceptor.attach(scene.add(0xffb10), {
  onEnter(a) {
    if (!inBuild) return;
    this.on = true;
    const n = a[2].toInt32() - a[1].toInt32();
    if (depth++ === 0) bsp = { kind: 'bsp', net: curNet, n, c0: counter(), calls: [] };
    bsp.calls.push([n, counter()]);
  },
  onLeave() {
    if (!this.on) return;
    if (--depth === 0) { bsp.c1 = counter(); out.write(JSON.stringify(bsp) + '\n'); bsp = null; }
  },
});
Interceptor.attach(scene.add(0xfaee0), {
  onEnter() { this.net = this.context.ecx; curNet = this.net.toString(); inBuild++; },
  onLeave() {
    const net = this.net;
    inBuild--;
    try { dumpOut(net); } catch (e) { out.write(JSON.stringify({ kind: 'err', where: 'out', e: String(e) }) + '\n'); }
    seen.delete(net.toString());
  },
});
