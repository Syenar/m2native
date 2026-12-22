// Record network path queries (scene.dll xNetwork::xGoal::ePoint::GetPath
// 0x101007a0) with their inputs, the A* result and the gates BuildPath
// makes.
//
// Load together with record_pnet.js before the mission starts, so the
// networks the queries run on are recorded too (they are matched by the
// `net` pointer). Writes one line per query to <tmp>/m2oracle-<pid>-path.jsonl,
// floats as raw u32 bits:
//   {net, slot, from:[x,y], to:[x,y], fromC:[x,y], toC:[x,y],
//    rect:[x0,y0,x1,y1], radius, partial, smooth, taskFlag, maxCost,
//    found, best, built, gates:[[node,px,py,dx,dy,t,cost]...],
//    rebuilds, terrain, disables}
//   from/to are as passed in, fromC/toC after clipping; rect is the first
//   clipper rectangle used; found is the node index A* stopped at (-1 if
//   none); gates are only set when BuildPath ran (built = 1).
//   rebuilds, terrain and disables count network edits seen since the
//   previous query started (block rebuilds, terrain rebuilds, obstacle
//   disables).
// Only reads memory.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-path.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const SMOOTH = scene.add(0x1b2164);
const GATES = scene.add(0x1b2358);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };

let cur = null;
let rebuilds = 0, terrain = 0, disables = 0;

Interceptor.attach(scene.add(0x1007a0), {
  onEnter() {
    const t = this.context.ecx;
    const handleTask = t.add(0x10).readPointer();
    const net = handleTask.add(0x30).readPointer();
    const task = t.add(0x18).readPointer();
    cur = {
      t, net,
      r: {
        net: net.toString(), slot: t.add(0x14).readS8(),
        from: us(t.add(4), 2), to: us(t.add(0x1c), 2),
        radius: u(handleTask.add(4)), partial: t.add(0x30).readU8(),
        smooth: u(SMOOTH), taskFlag: task.isNull() ? 0 : task.add(4).readU8(),
        maxCost: task.isNull() ? 0 : u(task.add(8)),
        rect: null, built: 0, gates: [], rebuilds, terrain, disables,
      },
    };
    rebuilds = 0; terrain = 0; disables = 0;
  },
  onLeave() {
    if (cur === null) return;
    const t = cur.t, r = cur.r;
    r.fromC = us(t.add(4), 2); r.toC = us(t.add(0x1c), 2);
    const found = t.add(0x28).readPointer();
    const nodes = cur.net.add(0x64).readPointer();
    r.found = found.isNull() ? -1 : found.sub(nodes).toUInt32() / 0x4c;
    r.best = u(t.add(0x2c));
    if (r.built) {
      const b = GATES.add(4).readPointer(), e = GATES.add(8).readPointer();
      const n = b.isNull() ? 0 : e.sub(b).toUInt32() / 0x1c;
      for (let i = 0; i < n; i++) {
        const g = b.add(i * 0x1c);
        const node = g.readPointer();
        r.gates.push([node.isNull() ? -1 : node.sub(nodes).toUInt32() / 0x4c].concat(us(g.add(4), 6)));
      }
    }
    out.write(JSON.stringify(r) + '\n'); out.flush();
    cur = null;
  },
});

// eHandle::Clip's rectangle helper: keep the first rectangle of a query.
Interceptor.attach(scene.add(0xf38f0), {
  onEnter(args) {
    if (cur !== null && cur.r.rect === null) cur.r.rect = us(args[1], 4);
  },
});

Interceptor.attach(scene.add(0x100130), {
  onEnter() { if (cur !== null) cur.r.built = 1; },
});

// Network edits after the build. Each block-rectangle rebuild
// (0x100f9210) is written as two lines, in order with the queries:
//   {kind:"rebuild", net, rect:[x0,y0,x1,y1], rng:[state,count],
//    obstacles:[...as record_pnet "in"...], blocks:{"<index>": {obs, edges}}}
//      before it runs (blocks in the rectangle only);
//   {kind:"rebuilt", net, ...the record_pnet "out" fields...} after it.
// Terrain rebuilds (0x100fa1c0) are only counted.
const rngVar = Process.getModuleByName('gembase.dll').getExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A');
function vec(obj, size) {
  const b = obj.add(4).readPointer(), e = obj.add(8).readPointer();
  if (b.isNull()) return [b, 0];
  return [b, e.sub(b).toUInt32() / size];
}
function obstacles(net, slots) {
  const r = [];
  const [ob, on] = vec(net.add(0xa8), 0x54);
  for (let i = 0; i < on; i++) {
    const o = ob.add(i * 0x54);
    const [vb, vn] = vec(o.add(0x28), 8);
    r.push({ costs: us(o.add(8), slots), verts: vn ? us(vb, vn * 2) : [], bbox: us(o.add(0x38), 4), blocks: us(o.add(0x48), 2), id: o.add(0x50).readU16(), flags: o.add(0x52).readU8() });
  }
  return r;
}
function state(net, kind) {
  const slots = u(net.add(0x5c));
  const r = { kind, net: net.toString(), nodes: [], portals: [], blocks: [] };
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
  return r;
}
Interceptor.attach(scene.add(0xf9210), {
  onEnter(args) {
    rebuilds++;
    const net = this.context.ecx;
    this.net = net;
    const lo = args[0], hi = args[1];
    const rect = [lo.readS32(), lo.add(4).readS32(), hi.readS32(), hi.add(4).readS32()];
    const slots = u(net.add(0x5c)), nx = u(net.add(0xdc));
    const rng = rngVar.readPointer();
    const r = { kind: 'rebuild', net: net.toString(), rect, rng: [u(rng), u(rng.add(4))], obstacles: obstacles(net, slots), blocks: {} };
    const [bb] = vec(net.add(0xcc), 0x40);
    for (let y = rect[1]; y <= rect[3]; y++) {
      for (let x = rect[0]; x <= rect[2]; x++) {
        const b = bb.add((y * nx + x) * 0x40);
        const [obb, obn] = vec(b, 4);
        const [eb, en] = vec(b.add(0x10), 0x14);
        const edges = [];
        for (let k = 0; k < en; k++) edges.push(us(eb.add(k * 0x14), 5));
        r.blocks[String(y * nx + x)] = { obs: obn ? us(obb, obn) : [], edges };
      }
    }
    out.write(JSON.stringify(r) + '\n');
  },
  onLeave() {
    out.write(JSON.stringify(state(this.net, 'rebuilt')) + '\n'); out.flush();
  },
});
Interceptor.attach(scene.add(0xfa1c0), { onEnter() { terrain++; } });
// Obstacle disable/enable (0x100f5c90, thiscall on the network: (_, obstacle
// index, on)): {kind:"disable", net, obstacle, on} before it runs, then a
// {kind:"disabled", ...state} line after it.
Interceptor.attach(scene.add(0xf5c90), {
  onEnter(args) {
    disables++;
    this.net = this.context.ecx;
    this.skip = args[1].toInt32() < 0;
    out.write(JSON.stringify({ kind: 'disable', net: this.net.toString(), obstacle: args[1].toInt32(), on: args[2].toInt32() & 0xff }) + '\n');
  },
  onLeave() {
    if (!this.skip) out.write(JSON.stringify(state(this.net, 'disabled')) + '\n');
    out.flush();
  },
});
