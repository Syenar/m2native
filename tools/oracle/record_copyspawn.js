// Record what the synced generator is stepped by while RandomizeALL's
// copies pass (0x41b3f0) puts a super's copies down: per copy the place
// pick 0x411cc0, the eSpawn of the copy (its grass clearing 0x545980 and
// whatever its extenders draw on creation), 0x41dc90 (EntityNationality),
// the two Building quants 0x54a2c0 -> 0x549820 around the health set
// 0x56d260, the painter extender and the tags (asm 0x41b4c2..0x41b66c,
// REA CLI instructions of Majesty2.exe 0x41b3f0). The port makes 133 draws
// for the first copy of 05_exp_03 (logovo_serpent at (146.56, -46.24)),
// the game 140 (rnd-3120); this names the other 7.
//
// Load with record_randomizer.js (which forces the mode on), after
// background.js and before startmission.js. Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-copyspawn.jsonl, in order, only inside the
// copies pass:
//   {ev:"in"|"out", f, c, ...}  a hooked call (f) with the counter
//   {ev:"d", site, n, c}       n steps charged to a probed reader site
//                              (as record_rng.js: steps after a probe are
//                              charged to it until the next probe)
// Picks (1,932+ steps each) are summarised by their in/out lines only.
'use strict';
const SITES = [0x40a949,0x411dd3,0x411e03,0x413dab,0x4140d6,0x414199,0x414345,0x4148c7,0x414b15,0x414dd5,0x414ef7,0x41b47f,0x41c978,0x41ca13,0x421b93,0x421bb3,0x439fbf,0x43a009,0x43a02a,0x43a045,0x462a7a,0x462a9d,0x462b62,0x462b85,0x462d63,0x462d86,0x47682b,0x476a0d,0x476a90,0x476b3c,0x48f1a2,0x48f20b,0x48f6da,0x48f960,0x49e3db,0x49fd52,0x49fddf,0x49fe35,0x4a91c5,0x4b63fe,0x4b68c5,0x4b6ab2,0x4b6e6b,0x4bae60,0x4bae90,0x4c7bc5,0x4c87b8,0x4e26d0,0x4e64c8,0x4f7bd0,0x504afb,0x517726,0x5177e3,0x517852,0x518193,0x51dc95,0x527dfc,0x52c0b3,0x52de71,0x52dfcb,0x52e017,0x535edc,0x541356,0x54302e,0x54305a,0x54308b,0x54502b,0x545461,0x54546f,0x54547d,0x5454d5,0x545937,0x545945,0x545953,0x545cbc,0x559d65,0x559de0,0x559e6d,0x55a0a3,0x55a0e1,0x5623e9,0x56242b,0x5687ce,0x5687fc,0x568829,0x5688ac,0x56896d,0x568a2e,0x56e2a4,0x5740ba,0x59416b,0x59428b,0x5b3d80,0x6588f3,0x6589d5,0x658a49,0x658a81,0x65d954,0x65d96f,0x65d98a,0x65da74,0x66c841,0x66c8a8,0x66c8fb,0x66c950,0x685750,0x687d81,0x68a982,0x68c573,0x68d314,0x68d451,0x68e470,0x68ffa4,0x6b6120,0x6bbcef,0x6bbe2c,0x6c2176,0x6ded1b,0x705435,0x719480,0x71be88,0x71c086,0x745340,0x74539d];
const MODULE_SITES = { 'scene.dll': [0x10013300,0x1002bca0,0x10031c70,0x100326a0,0x10032ca0,0x10032ee0,0x1004ec10,0x1005d850,0x10067680,0x1006ada0,0x10074170,0x1008d990,0x100b1e00,0x100bb110,0x100bb1b0,0x100bb2d0,0x100bbdd0,0x100bbe90,0x100bc1f0,0x100bc730,0x100c9d80,0x100cac20,0x100cb5c0,0x100cb850,0x100d8410,0x100e2dd0,0x100e3050,0x100ee4c0,0x100ef890,0x100efa40,0x100eff80,0x100f0090,0x100ff970,0x100ffb10], 'render.dll': [0x10011860,0x100127c0,0x10012b60,0x10012c50,0x10013470,0x100134f0,0x10014db0,0x10018590,0x100196e0,0x1004a2a0,0x1004a550],
  'ps.dll': [0x100048c0,0x10006d70,0x100070d0,0x10007280,0x10007460,0x10007c30,0x100085e0,0x100086f0,0x10009c30],
  'features.dll': [0x100046c0,0x10005d10,0x10005ef0,0x1000bd60,0x1000be80,0x1000be90,0x10014540,0x1001b5d0,0x10020250,0x10021990,0x10024b20,0x10025fa0,0x100317c0,0x10035f10],
  'app.dll': [0x1000ead0,0x1000ec90],
  'geometry.dll': [0x100077d0,0x10007890],
  'Multiplayer.dll': [0x1001f360] };
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-copyspawn.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const synced = ptr(0x87d0d0).readPointer().add(0x550);
const cnt = () => synced.add(4).readU32();
let on = false, pick = false, last = '?', lastC = 0;
function settle() {
  const c = cnt();
  if (on && !pick && c !== lastC) log({ ev: 'd', site: last, n: (c - lastC) >>> 0, c });
  lastC = c;
}
const f32 = (p) => { try { return Math.round(p.readFloat() * 1e4) / 1e4; } catch (e) { return null; } };
Interceptor.attach(ptr(0x41b3f0), {
  onEnter() { on = true; lastC = cnt(); last = 'copies'; log({ ev: 'in', f: 'copies', c: lastC }); },
  onLeave() { settle(); log({ ev: 'out', f: 'copies', c: cnt() }); on = false; },
});
const hook = (addr, f, enter, leave) => Interceptor.attach(addr, {
  onEnter(a) { if (!on) return; settle(); const o = { ev: 'in', f, c: cnt() }; if (enter) Object.assign(o, enter.call(this, a)); log(o); last = f; },
  onLeave(r) { if (!on) return; settle(); const o = { ev: 'out', f, c: cnt() }; if (leave) Object.assign(o, leave.call(this, r)); log(o); last = f + '>'; },
});
Interceptor.attach(ptr(0x411cc0), {
  onEnter() { if (on) { settle(); log({ ev: 'in', f: 'pick', c: cnt() }); pick = true; } },
  onLeave() { if (on) { pick = false; lastC = cnt(); log({ ev: 'out', f: 'pick', c: lastC }); last = 'pick>'; } },
});
// eSpawn -> eEntity* (IAT 0x87df7c, called at 0x41b562): the copy's creation.
hook(ptr(0x87df7c).readPointer(), 'spawn', null, function (r) { this.e = r; let b = null; try { b = r.add(0xb4).readU32(); } catch (e) {} return { e: r.toString(), b4: b }; });
hook(ptr(0x545980), 'grass');
hook(ptr(0x41dc90), 'nationality');
// Building quant (thiscall on the Building extender): last percent +0xc0,
// first-quant flag +0x80, in_build +0x74, visual state +0x50.
const bq = function () { const x = this.context.ecx; this.x = x; return { ext: x.toString(), c0: f32(x.add(0xc0)), f80: x.add(0x80).readU8(), ib: x.add(0x74).readU8(), vs: x.add(0x50).readS32() }; };
const bql = function () { const x = this.x; return { c0: f32(x.add(0xc0)), f80: x.add(0x80).readU8(), ib: x.add(0x74).readU8(), vs: x.add(0x50).readS32() }; };
hook(ptr(0x549820), 'bquant', bq, bql);
hook(ptr(0x546400), 'reload');
hook(ptr(0x547320), 'fires');
hook(ptr(0x542f80), 'pieces');
hook(ptr(0x547a30), 'rising');
hook(ptr(0x5485c0), 'falling');
hook(ptr(0x5431f0), 'state5d', function (a) { return { old: a[0].toInt32(), nw: a[1].toInt32() }; });
// Health set (thiscall on the Health extender): value +0x1c, max +0x24.
hook(ptr(0x56d260), 'hpset', function (a) { const x = this.context.ecx; this.x = x; const b = new ArrayBuffer(4); new DataView(b).setUint32(0, a[0].toUInt32(), true); return { v: f32(x.add(0x1c)), max: f32(x.add(0x24)), to: Math.round(new DataView(b).getFloat32(0, true) * 1e4) / 1e4 }; }, function () { return { v: f32(this.x.add(0x1c)) }; });
hook(ptr(0x71bcc0), 'fxstart');
hook(ptr(0x71c000), 'fxnotify', function (a) { let n = null; try { n = a[0].readU32(); } catch (e) {} return { n }; });
hook(ptr(0x87df40).readPointer(), 'extcreate', function (a) { let s = null; try { s = a[0].readCString(); } catch (e) {} return { name: s }; });
hook(ptr(0x87dedc).readPointer(), 'tags');
const bad = [];
for (const a of SITES) {
  const site = '0x' + a.toString(16);
  try { Interceptor.attach(ptr(a), function () { if (!on) return; settle(); last = site; }); } catch (e) { bad.push(site + ':' + e); }
}
for (const m in MODULE_SITES) {
  const mod = Process.findModuleByName(m);
  if (!mod) { bad.push(m + ': not loaded'); continue; }
  for (const a of MODULE_SITES[m]) {
    const site = m.split('.')[0] + ':0x' + a.toString(16);
    try {
      Interceptor.attach(mod.base.add(a - 0x10000000), { onEnter() { if (!on) return; settle(); last = site; }, onLeave() { if (!on) return; settle(); last = site + '>'; } });
    } catch (e) { bad.push(site + ':' + e); }
  }
}
send({ copyspawn: 'recording', bad });
