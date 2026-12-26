// eHeightmap::Include (scene 0x100b5e70) at work: for sampled cells, the
// Altitude the game reads (called again here with the same arguments, on
// the same thread), the land position, the FPU control word, the source
// cell and the height Include writes (docs/gaps.md "Terrain regions").
// Load before the mission starts (after background.js). Only reads memory
// (and calls Altitude, a const function).
//
// [O, REA assembly of 0x100b5e70]: Include is thiscall (this = dest; args
// src, Vec3 *pos, Matrix33 *, box). In its cell loop ESI is the dest cell
// (0x100b6643) and EBP the source cell (0x100b6671) when it calls Altitude
// 0x100b3e50(src, Vec2 *, 0) from 0x100b6674; it then adds pos z
// (0x100b6685), multiplies by 100 (0x100b66dc) and stores ftol (0x100b66e7).
// Writes <tmp>/m2oracle-<pid>-include.jsonl: {ev:"include", pos, m, box,
// cw} per call, then {ev:"cell", p:[x,y], alt, src:[h,t], dst:[h,t]} for
// the sampled cells (the first 2000 of a call, then every 37th).
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-include.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const scn = Process.getModuleByName('scene.dll');
const at = (va) => scn.base.add(va - 0x10000000);
const include = at(0x100b5e70), altitudeAddr = at(0x100b3e50), fromInclude = at(0x100b6679);
// Altitude through a stub that stores its x87 result as a double (a
// NativeFunction 'float' thiscall read garbage, run inc-45176).
const altCode = Memory.alloc(Process.pageSize);
Memory.patchCode(altCode, 64, (c) => { const w = new X86Writer(c, { pc: altCode }); w.putBytes([0x55, 0x89, 0xe5, 0x6a, 0x00, 0xff, 0x75, 0x10, 0x8b, 0x4d, 0x08]); w.putCallAddress(altitudeAddr); w.putBytes([0x8b, 0x45, 0x0c, 0xdd, 0x18, 0xc9, 0xc3]); w.flush(); });
const altStub = new NativeFunction(altCode, 'void', ['pointer', 'pointer', 'pointer']);
const altOut = Memory.alloc(8);
const altitude = (src, pt) => { altStub(src, altOut, pt); return altOut.readDouble(); };
// fnstcw [arg]
const cwCode = Memory.alloc(Process.pageSize);
Memory.patchCode(cwCode, 16, (c) => { const w = new X86Writer(c, { pc: cwCode }); w.putBytes([0x8b, 0x44, 0x24, 0x04, 0xd9, 0x38, 0xc3]); w.flush(); });
const fnstcw = new NativeFunction(cwCode, 'void', ['pointer']);
const cwBuf = Memory.alloc(4);
let calls = 0, inInclude = false, n = 0, pending = [], busy = false;
Interceptor.attach(include, {
  onEnter(a) {
    const sp = this.context.esp;
    const src = sp.add(4).readPointer(), pos = sp.add(8).readPointer(), m = sp.add(12).readPointer(), box = sp.add(16).readPointer();
    fnstcw(cwBuf);
    const f = (p, k) => { const r = []; for (let i = 0; i < k; i++) r.push(p.add(4 * i).readFloat()); return r; };
    log({ ev: 'include', call: calls, dest: this.context.ecx.toString(), src: src.toString(), pos: f(pos, 3), posBits: [pos.readU32(), pos.add(4).readU32(), pos.add(8).readU32()], m: f(m, 9), box: box.isNull() ? null : f(box, 4), cw: cwBuf.readU16() });
    calls++; inInclude = true; n = 0; pending = [];
  },
  onLeave() {
    for (const c of pending) { c.dst = [c.d.readS16(), c.d.add(2).readU16()]; delete c.d; log(c); }
    pending = []; inInclude = false;
  },
});
Interceptor.attach(altitudeAddr, {
  onEnter(a) {
    if (busy || !inInclude || !this.returnAddress.equals(fromInclude)) return;
    const k = n++;
    if (k >= 2000 && k % 37 !== 0) return;
    const ctx = this.context, src = ctx.ecx, pt = a[0];
    const p = [pt.readFloat(), pt.add(4).readFloat()], pb = [pt.readU32(), pt.add(4).readU32()];
    busy = true;
    let alt = null;
    try { alt = altitude(src, pt); } catch (e) { alt = String(e); }
    busy = false;
    pending.push({ ev: 'cell', k, p, pb, alt, src: [ctx.ebp.readS16(), ctx.ebp.add(2).readU16()], before: [ctx.esi.readS16(), ctx.esi.add(2).readU16()], d: ctx.esi });
  },
});
send({ record_include: true, base: scn.base.toString() });
