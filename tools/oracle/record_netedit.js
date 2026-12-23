// Record path network edits during play (scene.dll pp_network), and probe
// the walker passage-cost paths (docs/simulation.md 3.5, 3.6).
//
// Load in GameStateLevel (after unpause.js). The first time a network is
// touched its whole state is written ("snap"), so no record_pnet.js run is
// needed; every later edit is written in call order:
//   {kind:"snap", net, S, origin, nx, ny, slots, r, obstacles, obstacleFree,
//    pending, blocks:[{obs, edges, tree, nodes}], nodes, portals, nodeFree,
//    portalFree, rng}
//   {kind:"insert", net, id, unit, clone, costs, shape, index, obstacle,
//    edges, blocks}    one per shape insert (0x100f96f0), as
//                       record_obstacles.js
//   {kind:"remove", net, index}  before 0x100f7c80 (per network removal)
//   {kind:"removed", net, index, obstacle, obstacleFree, pending, blocks:
//    {"<bi>": {obs, edges}}}     after it (the removed block range)
//   {kind:"apply", net, pending, rng}  at 0x100faa90 with a non-empty queue
//   {kind:"rebuild", net, rect, rng}   before 0x100f9210
//   {kind:"rebuilt", ...record_path "rebuilt" fields...} after it (only the
//    first FULL of them; later ones carry only {kind, net, nodes count})
//   {kind:"disable", net, obstacle, on} / {kind:"disabled", ...state}
//   {kind:"terrain", net}             0x100fa1c0 (not modelled)
//   {kind:"probe", t, counts}          every 5 s: calls seen so far of
//     eHandle(eEntity*) 0x100f3a60 by return address, PassageCost
//     0x100ee9f0 with a walker entity (handle +0 set), ePath::IsPassable
//     0x10101de0, eCarPathBuilder IsPassable 0x10104250, Try 0x101047f0,
//     TrySpline 0x101045d0.
// Floats are raw u32 bits. Only reads memory. Writes
// <tmp>/m2oracle-<pid>-netedit.jsonl.
'use strict';
const FULL = 400;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-netedit.jsonl', 'w');
const scn = Process.getModuleByName('scene.dll');
const scene = scn.base;
const s = (va) => scene.add(va - 0x10000000);
const S_PTR = s(0x101b2294);
const rngVar = Process.getModuleByName('gembase.dll').getExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A');
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
function vec(obj, size) {
  const b = obj.add(4).readPointer(), e = obj.add(8).readPointer();
  if (b.isNull()) return [b, 0];
  return [b, e.sub(b).toUInt32() / size];
}
const write = (o) => { out.write(JSON.stringify(o) + '\n'); };
setInterval(() => out.flush(), 1000);
function rngNow() { const r = rngVar.readPointer(); return [u(r), u(r.add(4))]; }
function className(obj) {
  try {
    const col = obj.readPointer().sub(4).readPointer();
    const name = col.add(0xc).readPointer().add(8).readCString();
    const m = /^\.\?AV(\w+)@/.exec(name);
    return m ? m[1] : name;
  } catch (e) { return '?'; }
}
function obstacle(net, i, slots) {
  const o = net.add(0xac).readPointer().add(i * 0x54);
  const [vb, vn] = vec(o.add(0x28), 8);
  return { costs: us(o.add(8), slots), verts: vn ? us(vb, vn * 2) : [], bbox: us(o.add(0x38), 4), blocks: us(o.add(0x48), 2), id: o.add(0x50).readU16(), flags: o.add(0x52).readU8() };
}
function obstacles(net, slots) {
  const [, on] = vec(net.add(0xa8), 0x54);
  const r = [];
  for (let i = 0; i < on; i++) r.push(obstacle(net, i, slots));
  return r;
}
function list(obj, size, words) {
  const [b, n] = vec(obj, size);
  const r = [];
  for (let i = 0; i < n; i++) r.push(words === 1 ? u(b.add(i * size)) : us(b.add(i * size), words));
  return r;
}
function blockLists(net, bi) {
  const b = net.add(0xd0).readPointer().add(bi * 0x40);
  return { obs: list(b, 4, 1), edges: list(b.add(0x10), 0x14, 5) };
}
function state(net, kind, full) {
  const slots = u(net.add(0x5c));
  const r = { kind, net: net.toString(), nodes: [], portals: [], blocks: [] };
  const [nb, nn] = vec(net.add(0x60), 0x4c);
  for (let i = 0; i < nn; i++) {
    const n = nb.add(i * 0x4c);
    const [pb, pn] = vec(n, 4);
    r.nodes.push({ flags: u(n.add(0x1c)), c: us(n.add(0x24), 2), f: us(n.add(0x2c), slots), b: [n.add(0x20).readS16(), n.add(0x22).readS16()], p: pn ? us(pb, pn) : [] });
  }
  r.nodeFree = list(net.add(0x70), 4, 1);
  const [qb, qn] = vec(net.add(0x84), 0x38);
  for (let i = 0; i < qn; i++) {
    const q = qb.add(i * 0x38);
    r.portals.push({ a: u(q), b: u(q.add(4)), costs: us(q.add(8), slots), seg: us(q.add(0x28), 4) });
  }
  r.portalFree = list(net.add(0x94), 4, 1);
  const [bb, bn] = vec(net.add(0xcc), 0x40);
  for (let i = 0; i < bn; i++) {
    const b = bb.add(i * 0x40);
    const blk = { tree: list(b.add(0x20), 0x18, 6), nodes: list(b.add(0x30), 4, 1) };
    if (full) { blk.obs = list(b, 4, 1); blk.edges = list(b.add(0x10), 0x14, 5); }
    r.blocks.push(blk);
  }
  return r;
}
const seen = new Set();
function snap(net) {
  const k = net.toString();
  if (seen.has(k)) return;
  seen.add(k);
  const slots = u(net.add(0x5c));
  const r = state(net, 'snap', true);
  Object.assign(r, {
    S: u(S_PTR), origin: us(net.add(0x28), 2), nx: u(net.add(0xdc)), ny: u(net.add(0xe0)), slots, r: us(net.add(0x20), 2),
    obstacles: obstacles(net, slots), obstacleFree: list(net.add(0xb8), 4, 1), pending: list(net.add(0xe4), 16, 4), rng: rngNow(),
  });
  write(r);
}

// Shape inserts (0x100f9fa0 -> 0x100f96f0).
let outer = null;
Interceptor.attach(s(0x100f9fa0), {
  onEnter(args) {
    snap(this.context.ecx);
    const ent = args[1];
    outer = { id: args[2].toInt32() & 0xff, unit: ent.isNull() ? 0 : ent.add(0xb7).readU8() & 1 };
  },
  onLeave() { outer = null; },
});
Interceptor.attach(s(0x100f96f0), {
  onEnter(args) {
    const net = this.context.ecx, shape = args[0];
    snap(net);
    const slots = u(net.add(0x5c));
    const type = className(shape);
    const raw = us(shape.add(4), 16);
    let poly = [];
    if (type.indexOf('ePolygon2') >= 0) {
      const data = shape.add(0xc).readPointer(), n = shape.add(0x20).readS32();
      if (n > 0 && n < 1000) poly = us(data, n * 15);
    }
    this.net = net; this.slots = slots;
    this.r = { kind: 'insert', net: net.toString(), id: outer ? outer.id : -1, unit: outer ? outer.unit : 0, clone: args[2].toInt32() & 0xff, costs: us(args[1], 8), shape: { type, raw, poly }, free: list(net.add(0xb8), 4, 1) };
  },
  onLeave() {
    const net = this.net, r = this.r;
    const idx = net.add(200).readS32();
    r.index = idx;
    if (idx >= 0) r.obstacle = obstacle(net, idx, this.slots);
    write(r);
  },
});
// Per-network removal 0x100f7c80 (thiscall: bounding object, index).
Interceptor.attach(s(0x100f7c80), {
  onEnter(args) {
    const net = this.context.ecx;
    snap(net);
    this.net = net;
    this.idx = args[1].toInt32();
    this.o = this.idx >= 0 ? obstacle(net, this.idx, u(net.add(0x5c))) : null;
    write({ kind: 'remove', net: net.toString(), index: this.idx });
  },
  onLeave() {
    if (this.idx < 0) return;
    const net = this.net, nx = u(net.add(0xdc));
    const b0 = this.o.blocks[0], b1 = this.o.blocks[1];
    const blocks = {};
    for (let y = b0 >>> 16; y <= b1 >>> 16; y++) for (let x = b0 & 0xffff; x <= (b1 & 0xffff); x++) blocks[String(y * nx + x)] = blockLists(net, y * nx + x);
    write({ kind: 'removed', net: net.toString(), index: this.idx, obstacle: obstacle(net, this.idx, u(net.add(0x5c))), obstacleFree: list(net.add(0xb8), 4, 1), pending: list(net.add(0xe4), 16, 4), blocks });
  },
});
Interceptor.attach(s(0x100faa90), {
  onEnter() {
    const net = this.context.ecx;
    const p = list(net.add(0xe4), 16, 4);
    if (p.length) { snap(net); write({ kind: 'apply', net: net.toString(), pending: p, rng: rngNow() }); }
  },
});
let rebuilt = 0;
Interceptor.attach(s(0x100f9210), {
  onEnter(args) {
    const net = this.context.ecx;
    snap(net);
    this.net = net;
    const lo = args[0], hi = args[1];
    write({ kind: 'rebuild', net: net.toString(), rect: [lo.readS32(), lo.add(4).readS32(), hi.readS32(), hi.add(4).readS32()], rng: rngNow() });
  },
  onLeave() {
    if (rebuilt++ < FULL) write(state(this.net, 'rebuilt', false));
    else write({ kind: 'rebuilt', net: this.net.toString(), short: 1 });
  },
});
Interceptor.attach(s(0x100fa1c0), { onEnter() { snap(this.context.ecx); write({ kind: 'terrain', net: this.context.ecx.toString() }); } });
Interceptor.attach(s(0x100f5c90), {
  onEnter(args) {
    this.net = this.context.ecx;
    snap(this.net);
    this.skip = args[1].toInt32() < 0;
    write({ kind: 'disable', net: this.net.toString(), obstacle: args[1].toInt32(), on: args[2].toInt32() & 0xff });
  },
  onLeave() { if (!this.skip && rebuilt < FULL) write(state(this.net, 'disabled', false)); },
});

// Walker probes.
const counts = { ehandle: {}, walkerCost: 0, areaCost: 0, pathIsPassable: 0, carIsPassable: 0, carTry: 0, carTrySpline: 0 };
Interceptor.attach(s(0x100f3a60), {
  onEnter() {
    const ret = this.returnAddress;
    const m = ret.compare(scene) >= 0 && ret.compare(scene.add(scn.size)) < 0 ? 'scene+' + ret.sub(scene).toString(16) : ret.toString();
    counts.ehandle[m] = (counts.ehandle[m] || 0) + 1;
  },
});
Interceptor.attach(s(0x100ee9f0), {
  onEnter() {
    counts.areaCost++;
    const h = this.context.esp.add(4).readPointer();
    if (!h.readPointer().isNull()) counts.walkerCost++;
  },
});
Interceptor.attach(s(0x10101de0), { onEnter() { counts.pathIsPassable++; } });
Interceptor.attach(s(0x10104250), { onEnter() { counts.carIsPassable++; } });
Interceptor.attach(s(0x101047f0), { onEnter() { counts.carTry++; } });
Interceptor.attach(s(0x101045d0), { onEnter() { counts.carTrySpline++; } });
const t0 = Date.now();
setInterval(() => write({ kind: 'probe', t: Date.now() - t0, counts }), 5000);
