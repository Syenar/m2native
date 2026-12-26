// The building-ground flattening at work (docs/gaps.md "Terrain regions"):
// each call of 0x54e8b0 with its caller and the owner entity's position
// (+0x54..+0x5c) at entry, each SetPlacement 0x54e8b0 calls on the
// entities near the owner afterwards (scene 0x10003c80 entered from
// 0x54ef90) with the
// entity's position before and after, each 0x53d190 (the "m2dummy" spawn)
// and each eLand::UpdateHeightmap (scene 0x100a4560) with its caller and
// box. Load before the mission starts (after background.js). Only reads
// memory.
//
// [O, REA assembly of 0x54e8b0]: thiscall on an extender (ECX); its owner
// (eExtender::Owner, import 0x87df0c) is kept at [ESP+0x18]; the
// flat height is the owner's +0x5c (0x54eb89, 0x54ece0); after
// UpdateHeightmap (0x54eee8) the loop 0x54ef67..0x54ef98 calls
// SetPlacement(0, 0) (import 0x87df84) at 0x54ef90 on each entity within
// a radius of the owner. (Hooks inside 0x54e8b0, at 0x54e91a, 0x54ef8c and
// 0x54ef92, crashed the game after the first flatten, run flat-43880.)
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
// eExtender::Owner through the import the game calls (IAT 0x87df0c), a
// const getter.
const owner = new NativeFunction(x(0x87df0c).readPointer(), 'pointer', ['pointer'], 'thiscall');
Interceptor.attach(x(0x54e8b0), {
  onEnter() {
    const o = owner(this.context.ecx);
    log({ ev: 'flatten', seq: seq++, ext: hex(this.context.ecx), ret: hex(this.returnAddress), e: hex(o), pos: o.isNull() ? null : pos(o) });
  },
});
// SetPlacement (scene 0x10003c80, thiscall, ECX = the entity) when called
// from 0x54ef90 (returns to 0x54ef92).
const fromFlatten = x(0x54ef92);
Interceptor.attach(s(0x10003c80), {
  onEnter() { this.e = this.returnAddress.equals(fromFlatten) ? this.context.ecx : null; if (this.e) log({ ev: 'place', seq: seq++, e: hex(this.e), before: pos(this.e) }); },
  onLeave() { if (this.e) log({ ev: 'placed', seq: seq++, e: hex(this.e), after: pos(this.e) }); },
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
