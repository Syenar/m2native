// Cast kingdom spells in a running mission and record what the game does
// (docs/gameplay.md §6.19). Load in GameStateLevel after unpause.js; spawn
// targets and set the gold with exec.js first, then UNLOAD exec.js (both
// replace GetMessageA).
//
// Casts: <tmp>/m2oracle-<pid>-casts.txt, one per line:
//   !<console command>      run it (ExecString), e.g. spawn more targets
//   wait                    skip one slot (GAP frames)
//   +<line>                 run in the same frame as the line before
//   <spell> <target>        target: a def name substring of a moving unit
//                           (nearest to the first hero), `self` (no
//                           target, the first hero's position) or `none`.
// Each cast runs what the local wand sender 0x5ada50 does, from the main
// thread's message loop: SpellCastContext ctor 0x659e30 (current player
// 0x6549f0, point), candidate gather 0x482050 (area spells) or the target
// itself (point spells, PointSpellWand), cooldown start 0x65bba0, cost cache
// 0x4de950 + multiplier 0x4de790, SpellCastUserAction ctor 0x5ad4a0,
// Game::ApplyUserAction, dtor 0x5ae7b0.
//
// Lines of <tmp>/m2oracle-<pid>-spells.jsonl (floats as raw u32 bits):
//   {ev:"spell", i, name, target, area, cd, cost, str, ch, pct, bld, live,
//    special, instant, local, dep:[..], fil:[..], inv}   the game's table
//   {ev:"cast", n, spell, now, pt:[3], frac0, cands:[{e,n,pos,hp,max,def}],
//    cache:[[x,y,name]..], mult, money0, money1, frac1, cdrec}
//   {ev:"range", d2}           0x4de2e0 entry (the squared distance)
//   {ev:"filter", e, n, kind, ret}       0x481ef0
//   {ev:"hchange", e, n, ch, str, hp0, hp1, max}   0x47ed40 (EDI = target)
//   {ev:"remain", start, dur, now}       0x65ba10 arguments
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-spells.jsonl', 'w');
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
function ext(e, idxAddr) {
  try {
    if (e.isNull()) return ptr(0);
    const t = e.add(0xa0).readPointer();
    if (t.isNull()) return ptr(0);
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
    const i = at(idxAddr).readU32();
    if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
    return b.add(4 * i).readPointer();
  } catch (e2) { return ptr(0); }
}
const HEALTH = 0xa0f118, RPG = 0xa12ff0;
const healthOf = (e) => { const h = ext(e, HEALTH); return h.isNull() ? null : [u32(h, 0x1c), u32(h, 0x24)]; };
const pos3 = (e) => [u32(e, 0x54), u32(e, 0x58), u32(e, 0x5c)];

// ---- the game's spell table (StackArray<Spell,50> at 0xac0ce0, 0x134 each)
const SPELLS = at(0xac0ce0);
const tags = (p) => { const n = p.readU32(); const r = []; for (let i = 0; i < n && i < 5; i++) r.push(tagName(p.add(4 + 4 * i).readPointer())); return r; };
function spellAt(i) { return SPELLS.add(4 + i * 0x134); }
function dumpSpells() {
  const n = SPELLS.readU32();
  for (let i = 0; i < n; i++) {
    const s = spellAt(i);
    log({ ev: 'spell', i, name: tagName(s.add(4).readPointer()), inv: tagName(s.add(0x40).readPointer()), target: u32(s, 0xbc), area: u32(s, 0xc0), cd: u32(s, 0xc4), cost: s.add(0xc8).readS32(), str: u32(s, 0xcc), ch: u32(s, 0xd0), pct: u32(s, 0xd8), live: u32(s, 0xf8), bld: u32(s, 0xfc), special: s.add(0x130).readU8(), instant: s.add(0x131).readU8(), local: s.add(0x132).readU8(), dep: tags(s.add(0x100)), fil: tags(s.add(0x118)) });
  }
}
function findSpell(name) {
  const n = SPELLS.readU32();
  for (let i = 0; i < n; i++) { const s = spellAt(i); if (tagName(s.add(4).readPointer()) === name) return s; }
  return null;
}

// ---- live units (FootMover tick 0x4ebb90, owner at mover +0x14)
const units = new Map();
Interceptor.attach(at(0x4ebb90), { onEnter() { try { const o = this.context.ecx.add(0x14).readPointer(); if (!units.has(o.toString())) units.set(o.toString(), o); } catch (e) {} } });
function alive(e) { const h = healthOf(e); return h !== null && f32(h[0]) > 0; }
function f32(b) { const t = Memory.alloc(4); t.writeU32(b); return t.readFloat(); }
function heroes() { return Array.from(units.values()).filter((e) => { const n = nameOf(e); return n && n.indexOf('hero_') >= 0 && alive(e); }); }
function pick(sub) {
  const hs = heroes(); if (!hs.length) return null;
  const h = hs[0], hp = h.add(0x54);
  // (Infinity reads as NaN under the game's FPU settings.)
  let best = null, bd = 1e30;
  for (const e of units.values()) {
    const n = nameOf(e); if (!n || n.indexOf(sub) < 0 || !alive(e)) continue;
    const dx = e.add(0x54).readFloat() - hp.readFloat(), dy = e.add(0x58).readFloat() - hp.add(4).readFloat();
    const d = dx * dx + dy * dy; if (d < bd) { bd = d; best = e; }
  }
  return best;
}

// ---- recorder hooks (the cast internals)
Interceptor.attach(at(0x4de2e0), { onEnter(a) { log({ ev: 'range', d2: a[1].toUInt32() }); } });
Interceptor.attach(at(0x481ef0), {
  onEnter(a) { this.r = { ev: 'filter', e: hex(a[0]), n: nameOf(a[0]), kind: a[2].toUInt32() }; },
  onLeave(r) { this.r.ret = r.toUInt32() & 0xff; log(this.r); },
});
Interceptor.attach(at(0x47ed40), {
  onEnter(a) { const e = this.context.edi; this.e = e; this.r = { ev: 'hchange', e: hex(e), n: nameOf(e), ch: a[0].toUInt32(), str: a[1].toUInt32(), h0: healthOf(e) }; },
  onLeave() { this.r.h1 = healthOf(this.e); log(this.r); },
});
Interceptor.attach(at(0x65ba10), { onEnter(a) { if (a[1].toUInt32()) log({ ev: 'remain', start: a[0].toUInt32(), dur: a[1].toUInt32(), now: a[2].toUInt32(), t: now() }); } });

// ---- the driver
const nf = (a, r, args, abi) => new NativeFunction(at(a), r, args, abi, { exceptions: 'propagate' });
const curKd = nf(0x6549f0, 'pointer', [], 'mscdecl');
const ctxCtor = nf(0x659e30, 'void', ['pointer', 'pointer', 'uint32', 'pointer'], 'thiscall');
const gather = nf(0x482050, 'void', ['pointer', 'float', 'pointer'], 'mscdecl');
const seGet = new NativeFunction(at(0x87d79c).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const cdStart = nf(0x65bba0, 'void', ['pointer', 'pointer'], 'thiscall');
// Frida does not read x87 float returns here: call through a thunk that
// stores ST0 to a cell. thunk(this, a0..an-1) is cdecl; ECX = this.
// (A CModule: Frida's own code memory; pages made executable by hand were
// refused here.)
const fcm = new CModule(`
#include <stdint.h>
uint32_t fcall1(void *fn, void *self, uint32_t a0) {
  float r;
  __asm__ __volatile__(
    "movl %%esp, %%esi\n\t"
    "pushl %3\n\t"
    "movl %2, %%ecx\n\t"
    "call *%1\n\t"
    "movl %%esi, %%esp\n\t"
    "fstps %0\n\t"
    : "=m"(r) : "m"(fn), "m"(self), "m"(a0) : "eax", "ecx", "edx", "esi", "memory");
  return *(uint32_t *)&r;
}
`);
const fcall1 = new NativeFunction(fcm.fcall1, 'uint32', ['pointer', 'pointer', 'uint32'], 'mscdecl', { exceptions: 'propagate' });
function fthunk(addr, n) {
  const fn = typeof addr === 'number' ? at(addr) : addr;
  return (self, a0) => fcall1(fn, self, a0.toUInt32 ? a0.toUInt32() : a0);
}
const cdFrac = fthunk(0x65bc90, 1);
const cacheSet = nf(0x4de950, 'void', ['pointer', 'pointer'], 'mscdecl');
const costMult = fthunk(0x4de790, 1);
const actCtor = nf(0x5ad4a0, 'void', ['pointer', 'pointer', 'pointer', 'uint32'], 'thiscall');
const actDtor = nf(0x5ae7b0, 'void', ['pointer'], 'thiscall');
const apply = new NativeFunction(at(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const kingdomOf = nf(0x654b60, 'pointer', ['pointer', 'pointer'], 'thiscall');
const CD_MGR = at(0xacffa4), KINGDOMS = at(0xacfeec);
const ref = (t) => { t.add(0x28).writeU32(t.add(0x28).readU32() + 1); return t; };

const defThunks = new Map();
function deff(addr, self, ch) {
  const k = addr.toString();
  if (!defThunks.has(k)) defThunks.set(k, fthunk(addr, 1));
  return defThunks.get(k)(self, ptr(ch));
}
function defence(e, ch) {
  const r = ext(e, RPG); if (r.isNull()) return null;
  const i = r.add(0x18), f = i.readPointer().add(0x20).readPointer();
  return deff(f, i, ch);
}
function cache() {
  const c = at(0xac49fc).readU32(), r = [];
  for (let i = 0; i < c && i < 100; i++) { const e = at(0xac4a00 + 4 * i).readPointer(); r.push([u32(e, 0x54), u32(e, 0x58), nameOf(e)]); }
  return r;
}
const fbits = (x) => { const t = Memory.alloc(4); t.writeFloat(x); return t.readU32(); };

let CASTS = [];
try { CASTS = File.readAllText(dir + '/m2oracle-' + Process.id + '-casts.txt').split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length && s[0] !== '#'); } catch (e) {}
const keep = [];
let stage = ''; // contexts and actions stay allocated
let ci = 0, frames = 0, mainTid = -1, dumped = false, nCast = 0;
Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
const msgs = [];
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const execStr = new NativeFunction(Process.getModuleByName('gembase.dll').getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl', { exceptions: 'propagate' });
function castOne(line) {
  if (line[0] === '!') { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(line.slice(1))); execStr(s, ptr(0)); log({ ev: 'cmd', cmd: line.slice(1), t: now() }); return; }
  if (line.startsWith('wait')) { log({ ev: 'wait', t: now() }); return; }
  const [name, tgt] = line.split(/\s+/);
  const s = findSpell(name);
  if (!s) { msgs.push('no spell ' + name); return; }
  const area = s.add(0xc0).readFloat();
  const hs = heroes();
  if (!hs.length) { msgs.push('no hero yet'); return false; }
  let target = null, pt;
  if (tgt && tgt !== 'self' && tgt !== 'none') {
    target = pick(tgt);
    if (!target) { msgs.push(line + ': no target'); return; }
    pt = target.add(0x54);
  } else pt = hs[0].add(0x54);
  const point = Memory.alloc(12); point.writeByteArray(pt.readByteArray(12));
  stage = 'const kd = curKd();'; const kd = curKd();
  const ctx = Memory.alloc(0x40); keep.push(ctx, point);
  stage = 'ctxCtor(ctx, kd, 0, '; ctxCtor(ctx, kd, 0, point);
  const vec = ctx.add(0x10);
  stage = 'if (area > 1.1920929'; if (area > 1.1920929e-7) gather(ctx.add(4), area, vec);
  else if (target) {
    // The picked entity (PointSpellWand): this context is never destroyed,
    // so its vector may point at script memory; the action copies it.
    const v = Memory.alloc(16); v.writePointer(target); keep.push(v);
    vec.add(4).writePointer(v); vec.add(8).writePointer(v.add(4)); vec.add(0xc).writePointer(v.add(16));
  }
  const ch = s.add(0xd0).readU32();
  stage = 'const cands = [];'; const cands = [];
  const vb = vec.add(4).readPointer(), ve = vec.add(8).readPointer();
  for (let p = vb; !vb.isNull() && p.compare(ve) < 0; p = p.add(4)) {
    const e = p.readPointer();
    cands.push({ e: hex(e), n: nameOf(e), pos: pos3(e), h: healthOf(e), def: defence(e, ch) });
  }
  const tag = s.add(4).readPointer();
  const mgr = seGet(CD_MGR);
  const rec = { ev: 'cast', n: nCast++, spell: name, t: now(), pt: [u32(point, 0), u32(point, 4), u32(point, 8)], cands };
  stage = 'rec.frac0 = cdFrac('; rec.frac0 = cdFrac(mgr, ref(tag));
  stage = 'cdStart(mgr, ref(tag'; cdStart(mgr, ref(tag));
  rec.frac1 = cdFrac(mgr, ref(tag));
  rec.sp = [u32(mgr, 0x14), u32(mgr, 0x18)];
  stage = 'cacheSet(s.add(0x100'; cacheSet(s.add(0x100), kd);
  rec.cache = cache();
  stage = 'const mb = costMult('; const mb = costMult(ptr(0), point);
  rec.mult = mb;
  const m = f32(mb);
  stage = 'const k = kingdomOf('; const k = kingdomOf(seGet(KINGDOMS), kd);
  rec.money0 = k.isNull() ? null : u32(k, 4);
  const slot = Memory.alloc(4); slot.writePointer(tag);
  const act = Memory.alloc(0x100); keep.push(slot, act);
  stage = 'actCtor(act, slot, c'; actCtor(act, slot, ctx, mb);
  rec.amult = u32(act, 0x48);
  log(rec);
  stage = 'apply(act);'; apply(act);
  log({ ev: 'cast_end', n: rec.n, money1: k.isNull() ? null : u32(k, 4), t: now() });
  stage = 'actDtor(act);'; actDtor(act);
  return true;
}
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
const GAP = 40;
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (this.threadId === mainTid) {
    if (!dumped) { dumped = true; try { dumpSpells(); } catch (e) { msgs.push('dump ' + e); } }
    if (ci < CASTS.length && ++frames >= GAP) {
      frames = 0;
      // A line starting with '+' runs in the same frame as the one before.
      do {
        const line = CASTS[ci].replace(/^\+/, '');
        try { castOne(line); } catch (e) { msgs.push(line + ' threw ' + e + ' at stage ' + stage); }
        ci++;
      } while (ci < CASTS.length && CASTS[ci][0] === '+');
    }
  }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
setInterval(() => { for (const m of msgs.splice(0)) log({ ev: 'msg', m }); }, 500);
