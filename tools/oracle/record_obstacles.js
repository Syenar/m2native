// Record obstacle insertion into path networks (scene.dll pp_network
// 0x100f9fa0 per-network insert, 0x100f96f0 shape insert).
//
// Load before the mission starts (with record_pnet.js, whose "in" line is
// the state these insertions should rebuild). Writes one line per shape
// insert to <tmp>/m2oracle-<pid>-obstacles.jsonl, floats as raw u32 bits:
//   {net, S, origin:[x,y], nx, ny, slots, r:[+0x20,+0x24],
//    id (0x100f9fa0's class id, -1 when called otherwise), unit (entity
//    +0xb7 bit 0), clone (0x100f96f0's flag), costs:[8],
//    shape:{type, raw:[16 dwords after the vtable], poly:[15 dwords per
//    vertex]}, index (obstacle slot, -1 if none),
//    obstacle:{costs, verts, bbox, blocks, id, flags},
//    edges:{"<block>": [[px,py,dx,dy,owner]...]} (this obstacle's edges),
//    blocks:[block indices listing it], free:[obstacle free list before]}
// type is the shape's class name from RTTI (eCircle2, eObb2, eBox2,
// ePolygon2, eCapsule2).
// Only reads memory.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-obstacles.jsonl', 'w');
const scene = Process.getModuleByName('scene.dll').base;
const S_PTR = scene.add(0x1b2294);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
function vec(obj, size) {
  const b = obj.add(4).readPointer(), e = obj.add(8).readPointer();
  if (b.isNull()) return [b, 0];
  return [b, e.sub(b).toUInt32() / size];
}
function className(obj) {
  try {
    const col = obj.readPointer().sub(4).readPointer();
    const name = col.add(0xc).readPointer().add(8).readCString();
    const m = /^\.\?AV(\w+)@/.exec(name);
    return m ? m[1] : name;
  } catch (e) { return '?'; }
}
let outer = null;
Interceptor.attach(scene.add(0xf9fa0), {
  onEnter(args) {
    const ent = args[1];
    outer = { id: args[2].toInt32() & 0xff, unit: ent.isNull() ? 0 : ent.add(0xb7).readU8() & 1 };
  },
  onLeave() { outer = null; },
});
Interceptor.attach(scene.add(0xf96f0), {
  onEnter(args) {
    const net = this.context.ecx, shape = args[0];
    const slots = u(net.add(0x5c));
    const type = className(shape);
    const raw = us(shape.add(4), 16);
    let poly = [];
    if (type.indexOf('ePolygon2') >= 0) {
      const data = shape.add(0xc).readPointer(), n = shape.add(0x20).readS32();
      if (n > 0 && n < 1000) poly = us(data, n * 15);
    }
    const [fb, fn] = vec(net.add(0xb8), 4);
    this.net = net; this.slots = slots;
    this.r = {
      net: net.toString(), S: u(S_PTR), origin: us(net.add(0x28), 2), nx: u(net.add(0xdc)), ny: u(net.add(0xe0)), slots, r: us(net.add(0x20), 2),
      id: outer ? outer.id : -1, unit: outer ? outer.unit : 0, clone: args[2].toInt32() & 0xff, costs: us(args[1], 8),
      shape: { type, raw, poly }, free: fn ? us(fb, fn) : [],
    };
  },
  onLeave() {
    const net = this.net, r = this.r;
    const idx = net.add(200).readS32();
    r.index = idx;
    if (idx >= 0) {
      const o = net.add(0xac).readPointer().add(idx * 0x54);
      const [vb, vn] = vec(o.add(0x28), 8);
      r.obstacle = { costs: us(o.add(8), this.slots), verts: vn ? us(vb, vn * 2) : [], bbox: us(o.add(0x38), 4), blocks: us(o.add(0x48), 2), id: o.add(0x50).readU16(), flags: o.add(0x52).readU8() };
      const nx = u(net.add(0xdc));
      const x0 = o.add(0x48).readU16(), y0 = o.add(0x4a).readU16(), x1 = o.add(0x4c).readU16(), y1 = o.add(0x4e).readU16();
      const bb = net.add(0xd0).readPointer();
      r.edges = {}; r.blocks = [];
      for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
        const bi = y * nx + x, b = bb.add(bi * 0x40);
        const [eb, en] = vec(b.add(0x10), 0x14);
        const mine = [];
        for (let k = 0; k < en; k++) { const e = eb.add(k * 0x14); if (e.add(0x10).readS32() === idx) mine.push(us(e, 5)); }
        if (mine.length) r.edges[String(bi)] = mine;
        const [ob, on] = vec(b, 4);
        for (let k = 0; k < on; k++) if (ob.add(k * 4).readS32() === idx) { r.blocks.push(bi); break; }
      }
    }
    out.write(JSON.stringify(r) + '\n');
    out.flush();
  },
});
