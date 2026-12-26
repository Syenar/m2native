// The building-ground flattening at work (docs/gaps.md "Terrain regions"):
// each call of 0x54e8b0 with its caller and the owner entity's position
// (+0x54..+0x5c) as it reads it, each SetPlacement 0x54e8b0 calls on the
// entities near the owner afterwards (hooked at its pushes 0x54ef8c, ECX = the entity; after it at 0x54ef92) with the
// entity's position before and after, each 0x53d190 (the "m2dummy" spawn)
// and each eLand::UpdateHeightmap (scene 0x100a4560) with its caller and
// box. Load before the mission starts (after background.js). Only reads
// memory.
//
// [O, REA assembly of 0x54e8b0]: thiscall on an extender (ECX); at
// 0x54e91a EAX is the owner (eExtender::Owner), kept at [ESP+0x18]; the
// flat height is the owner's +0x5c (0x54eb89, 0x54ece0); after
// UpdateHeightmap (0x54eee8) the loop 0x54ef67..0x54ef98 calls
// SetPlacement(0, 0) (import 0x87df84) at 0x54ef90 on each entity within
// a radius of the owner.
// Writes <tmp>/m2oracle-<pid>-flatten.jsonl.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-flatten.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const exe = Process.getModuleByName('Majesty2.exe');
const x = (va) => exe.base.add(va - 0x400000);
const scn = Process.getModuleByName('scene.dll');
const s = (va) => scn.base.add(va - 0x10000000);
const pos = (e) => [e.add(0x54).readFloat(), e.add(0x58).readFloat(), e.add(0x5c).readFloat()];
const hex = (p) => '0x' + p.toString(16);
let seq = 0;
Interceptor.attach(x(0x54e8b0), {
  onEnter() { log({ ev: 'flatten', seq: seq++, ext: hex(this.context.ecx), ret: hex(this.returnAddress) }); },
});
Interceptor.attach(x(0x54e91a), {
  onEnter() { const o = this.context.eax; if (!o.isNull()) log({ ev: 'owner', seq: seq++, e: hex(o), pos: pos(o) }); },
});
let placed = null;
Interceptor.attach(x(0x54ef8c), {
  onEnter() { placed = this.context.ecx; log({ ev: 'place', seq: seq++, e: hex(placed), before: pos(placed) }); },
});
Interceptor.attach(x(0x54ef92), {
  onEnter() { if (placed) log({ ev: 'placed', seq: seq++, e: hex(placed), after: pos(placed) }); placed = null; },
});
Interceptor.attach(x(0x53d190), {
  onEnter() { log({ ev: 'dummy', seq: seq++, ext: hex(this.context.ecx), ret: hex(this.returnAddress) }); },
});
Interceptor.attach(s(0x100a4560), {
  onEnter(a) {
    const b = a[0];
    log({ ev: 'update', seq: seq++, ret: hex(this.returnAddress), box: [0, 4, 8, 12].map((o) => b.add(o).readFloat()) });
  },
});
log({ ev: 'start', exe: hex(exe.base), scene: hex(scn.base) });
