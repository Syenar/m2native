// Drive research (and spell cost multipliers) in a running mission and
// record what the game does (docs/gameplay.md §6.19, "Research in the
// world"). Load in GameStateLevel after unpause.js; it replaces
// GetMessageA, so unload exec.js / record_spells.js first.
//
// Commands: <tmp>/m2oracle-<pid>-research.txt, one per line, one line
// every GAP frames:
//   !<console command>          run it (ExecString), e.g. m2SetPlayerGold
//   wait                        skip one slot
//   labs                        log every Laboratory seen (owner, entity
//                               id +0xa8, position)
//   invent <bldg> <invention>   InventUserAction (ctor 0x634d20, what the
//                               UI's 0x5aeea0 and the Kingdom Bot's
//                               0x673120 build) on the first lab whose
//                               owner's def name contains <bldg>, for the
//                               current player's kingdom descriptor
//                               (0x6549f0 -> kingdom 0x654b60 -> 0x4b16a0),
//                               then Game::ApplyUserAction
//   mult <spell> <bldg|all> <d,d,..>  cost cache 0x4de950 for the spell,
//                               then the multiplier 0x4de790 at points
//                               (x + d, y, z) of each matching lab owner
//                               (all: every lab)
// Labs are found by their quant (0x642b50; owner = ext +0x14).
//
// Lines of <tmp>/m2oracle-<pid>-research.jsonl (floats as raw u32 bits):
//   {ev:"lab_seen", l, o, n, id, pos}   first quant of a Laboratory
//   {ev:"act", line, bld, id, inv, kd, money0}     before ApplyUserAction
//   {ev:"apply", inv, id, t, money0, money1}       InventUserAction apply
//       0x635000 (money of the player's kingdom before/after)
//   {ev:"pm", t, args}                  PM invention wrapper 0x57eee0 entry
//   {ev:"cinv", t}                      CommodityInvention vt[16] 0x444d40
//   {ev:"invent_go", t, args}           Invent 0x644ec0
//   {ev:"start", t, o, n, inv}          Laboratory::StartInvent 0x642370
//   {ev:"can", t, o, inv, ret}          CanInvent 0x642170
//   {ev:"inv", t, i, name, p0, dt, time, p1}   Inventor 0x478300
//   {ev:"lab", t, o, n, c0, c1, name, p}       Lab quant 0x642b50 that pops
//   {ev:"invented", t, a}               mark invented 0x432180
//   {ev:"mult", spell, o, n, d, pt, mult, d2s}
//   {ev:"msg", m}
'use strict';
const GAP = 40;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-research.jsonl', 'w');
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o).readU32();
const hex = (p) => p.toString();
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const now = () => at(0x87d090).readPointer().readU32();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const tagName = (t) => (t.isNull() ? null : stdString(t.add(0xc)));
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const pos3 = (e) => [u32(e, 0x54), u32(e, 0x58), u32(e, 0x5c)];
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');

// ---- hooks
const labs = new Map();
Interceptor.attach(at(0x642b50), {
  onEnter() {
    this.r = null;
    const l = this.context.ecx;
    const k = l.toString();
    try {
      if (!labs.has(k)) {
        const o = l.add(0x14).readPointer();
        labs.set(k, o);
        log({ ev: 'lab_seen', t: now(), l: k, o: hex(o), n: nameOf(o), id: o.add(0xa8).readU16(), pos: pos3(o) });
      }
      const c = u32(l, 0x38);
      if (!c) return;
      this.l = l;
      const node = l.add(0x34).readPointer().readPointer(), inv = node.add(8).readPointer();
      const o = l.add(0x14).readPointer();
      this.r = { ev: 'lab', t: now(), o: hex(o), n: nameOf(o), c0: c, name: stdString(inv.add(4).readPointer().add(4)), p: u32(inv, 0x10) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.c1 = u32(this.l, 0x38); if (this.r.c1 !== this.r.c0) log(this.r); } },
});
Interceptor.attach(at(0x478300), {
  onEnter() {
    try {
      const i = this.context.ecx;
      this.i = i;
      const info = i.add(4).readPointer();
      this.r = { ev: 'inv', t: now(), i: hex(i), name: stdString(info.add(4)), p0: u32(i, 0x10), dt: delta.readU32(), time: u32(info, 0x48) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.p1 = u32(this.i, 0x10); log(this.r); } },
});
Interceptor.attach(at(0x642370), { onEnter(a) {
  try { const l = this.context.ecx, o = l.add(0x14).readPointer(); log({ ev: 'start', t: now(), o: hex(o), n: nameOf(o), inv: stdString(a[0].readPointer().add(0xc)), k: a[1].toUInt32() }); } catch (e) { log({ ev: 'start', t: now() }); }
} });
Interceptor.attach(at(0x642170), {
  onEnter(a) { try { this.r = { ev: 'can', t: now(), inv: stdString(a[0].readPointer().add(0xc)), k: a[1].toUInt32() }; } catch (e) { this.r = { ev: 'can', t: now() }; } },
  onLeave(r) { this.r.ret = r.toUInt32() & 0xff; log(this.r); },
});
Interceptor.attach(at(0x57eee0), { onEnter(a) { log({ ev: 'pm', t: now(), args: [a[0], a[1], a[2], a[3]].map((x) => x.toUInt32()) }); } });
Interceptor.attach(at(0x444d40), { onEnter() { log({ ev: 'cinv', t: now() }); } });
Interceptor.attach(at(0x644ec0), { onEnter(a) { log({ ev: 'invent_go', t: now(), args: [a[0], a[1], a[2]].map((x) => x.toUInt32()) }); } });
Interceptor.attach(at(0x432180), { onEnter(a) { let n = null; try { n = stdString(a[0].readPointer().add(0xc)); } catch (e) {} log({ ev: 'invented', t: now(), a: a[0].toUInt32(), inv: n }); } });

// ---- money of the current player's kingdom
const nf = (a, r, args, abi) => new NativeFunction(at(a), r, args, abi, { exceptions: 'propagate' });
const curKd = nf(0x6549f0, 'pointer', [], 'mscdecl');
const seGet = new NativeFunction(at(0x87d79c).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const kingdomOf = nf(0x654b60, 'pointer', ['pointer', 'pointer'], 'thiscall');
const kdId = nf(0x4b16a0, 'void', ['pointer', 'pointer'], 'thiscall');
const KINGDOMS = at(0xacfeec);
function myKingdom() { return kingdomOf(seGet(KINGDOMS), curKd()); }
function money() { const k = myKingdom(); return k.isNull() ? null : u32(k, 4); }
Interceptor.attach(at(0x635000), {
  onEnter() { try { const a = this.context.ecx; this.r = { ev: 'apply', t: now(), inv: stdString(a.add(8)), id: a.add(4).readU16(), a44: u32(a, 0x44), money0: money() }; } catch (e) { this.r = { ev: 'apply', t: now() }; } },
  onLeave() { try { this.r.money1 = money(); } catch (e) {} log(this.r); },
});

// ---- the driver
const actCtor = nf(0x634d20, 'void', ['pointer', 'pointer', 'pointer', 'pointer'], 'thiscall');
const apply = new NativeFunction(at(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const execStr = new NativeFunction(Process.getModuleByName('gembase.dll').getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl', { exceptions: 'propagate' });
const SPELLS = at(0xac0ce0);
function findSpell(name) {
  const n = SPELLS.readU32();
  for (let i = 0; i < n; i++) { const s = SPELLS.add(4 + i * 0x134); if (tagName(s.add(4).readPointer()) === name) return s; }
  return null;
}
const cacheSet = nf(0x4de950, 'void', ['pointer', 'pointer'], 'mscdecl');
const fcm = new CModule(`
#include <stdint.h>
uint32_t fcall1(void *fn, void *self, uint32_t a0) {
  float r;
  __asm__ __volatile__(
    "movl %%esp, %%esi\\n\\t"
    "pushl %3\\n\\t"
    "movl %2, %%ecx\\n\\t"
    "call *%1\\n\\t"
    "movl %%esi, %%esp\\n\\t"
    "fstps %0\\n\\t"
    : "=m"(r) : "m"(fn), "m"(self), "m"(a0) : "eax", "ecx", "edx", "esi", "memory");
  return *(uint32_t *)&r;
}
`);
const fcall1 = new NativeFunction(fcm.fcall1, 'uint32', ['pointer', 'pointer', 'uint32'], 'mscdecl', { exceptions: 'propagate' });
let d2s = null;
Interceptor.attach(at(0x4de2e0), { onEnter(a) { if (d2s) d2s.push(a[1].toUInt32()); } });
const keep = [];
const msgs = [];
function labsMatching(sub) {
  const r = [];
  for (const [l, o] of labs) { const n = nameOf(o); if (n && (sub === 'all' || n.indexOf(sub) >= 0)) r.push(o); }
  return r;
}
function runLine(line) {
  if (line[0] === '!') { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(line.slice(1))); execStr(s, ptr(0)); log({ ev: 'cmd', cmd: line.slice(1), t: now() }); return; }
  const w = line.split(/\s+/);
  if (w[0] === 'wait') return;
  if (w[0] === 'labs') { for (const [l, o] of labs) log({ ev: 'lab_list', t: now(), l, o: hex(o), n: nameOf(o), id: o.add(0xa8).readU16(), pos: pos3(o) }); return; }
  if (w[0] === 'invent') {
    const ls = labsMatching(w[1]);
    if (!ls.length) { msgs.push(line + ': no lab'); return; }
    const o = ls[0];
    const id = Memory.alloc(4); id.writeU16(o.add(0xa8).readU16());
    const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(w[2]));
    const k = myKingdom();
    if (k.isNull()) { msgs.push('no kingdom'); return; }
    const kd = Memory.alloc(8); kdId(k, kd);
    const act = Memory.alloc(0x100); keep.push(id, s, kd, act);
    actCtor(act, id, s, kd);
    log({ ev: 'act', t: now(), line, bld: nameOf(o), o: hex(o), id: id.readU16(), kd: kd.readU32(), money0: money() });
    apply(act);
    return;
  }
  if (w[0] === 'mult') {
    const sp = findSpell(w[1]);
    if (!sp) { msgs.push(line + ': no spell'); return; }
    cacheSet(sp.add(0x100), curKd());
    const dep = [], dn = sp.add(0x100).readU32();
    for (let i = 0; i < dn && i < 5; i++) dep.push(tagName(sp.add(0x104 + 4 * i).readPointer()));
    const cache = [], cn = at(0xac49fc).readU32();
    for (let i = 0; i < cn && i < 100; i++) { const e = at(0xac4a00 + 4 * i).readPointer(); cache.push([u32(e, 0x54), u32(e, 0x58), nameOf(e)]); }
    log({ ev: 'cache', t: now(), spell: w[1], dep, cache });
    for (const o of labsMatching(w[2])) {
      for (const d of w[3].split(',').map(Number)) {
        const pt = Memory.alloc(12); keep.push(pt);
        pt.writeFloat(o.add(0x54).readFloat() + d); pt.add(4).writeFloat(o.add(0x58).readFloat()); pt.add(8).writeFloat(o.add(0x5c).readFloat());
        d2s = [];
        const m = fcall1(at(0x4de790), ptr(0), pt.toUInt32());
        log({ ev: 'mult', t: now(), spell: w[1], o: hex(o), n: nameOf(o), opos: pos3(o), d, pt: [u32(pt, 0), u32(pt, 4), u32(pt, 8)], mult: m, d2s });
        d2s = null;
      }
    }
    return;
  }
  msgs.push('unknown: ' + line);
}
let LINES = [];
try { LINES = File.readAllText(dir + '/m2oracle-' + Process.id + '-research.txt').split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length && s[0] !== '#'); } catch (e) { msgs.push('no command file'); }
let li = 0, frames = 0, mainTid = -1;
Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (this.threadId === mainTid && li < LINES.length && ++frames >= GAP) {
    frames = 0;
    const line = LINES[li++];
    try { runLine(line); } catch (e) { msgs.push(line + ' threw ' + e); }
  }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
setInterval(() => { for (const m of msgs.splice(0)) log({ ev: 'msg', m }); }, 500);
send({ research: 'recording', lines: LINES.length });
