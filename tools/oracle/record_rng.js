// Record every step of the synced generator (`xRnd::randomizer`, pointer at
// IAT 0x87d0d0: +0 state, +4 counter) by the code that made it, so the
// port's draw order can be checked site by site (docs/missions.md §8.2).
// Every instruction that loads the generator pointer (the 126 readers of
// 0x87d0d0 that REA xrefs lists) gets a probe; the counter steps between one
// probe and the next are charged to the earlier site, which is exact while
// a reader's draws follow its load (the LCG is inlined at every site).
// Load right after attaching (before startmission.js) to see the load draws
// too. Only reads memory. (A hardware watchpoint on the counter crashed the
// game during the mission load.)
//
// Lines of <tmp>/m2oracle-<pid>-rng.jsonl (game time `t` in ms, eQuantImpl):
//   {ev:"q", t, c, s, d:{site:n,...}}  at each quant end whose counter moved:
//                                      counter, state, draws by site
//   {ev:"reset", t, from, c, s}        the counter was set back (seeding)
//   {ev:"call", t, site, from:{ret:n}} every 10 s: sampled callers of each
//                                      site (return address, 1 in 16 loads)
'use strict';
const SITES = [0x40a949,0x411dd3,0x411e03,0x413dab,0x4140d6,0x414199,0x414345,0x4148c7,0x414b15,0x414dd5,0x414ef7,0x41b47f,0x41c978,0x41ca13,0x421b93,0x421bb3,0x439fbf,0x43a009,0x43a02a,0x43a045,0x462a7a,0x462a9d,0x462b62,0x462b85,0x462d63,0x462d86,0x47682b,0x476a0d,0x476a90,0x476b3c,0x48f1a2,0x48f20b,0x48f6da,0x48f960,0x49e3db,0x49fd52,0x49fddf,0x49fe35,0x4a91c5,0x4b63fe,0x4b68c5,0x4b6ab2,0x4b6e6b,0x4bae60,0x4bae90,0x4c7bc5,0x4c87b8,0x4e26d0,0x4e64c8,0x4f7bd0,0x504afb,0x517726,0x5177e3,0x517852,0x518193,0x51dc95,0x527dfc,0x52c0b3,0x52de71,0x52dfcb,0x52e017,0x535edc,0x541356,0x54302e,0x54305a,0x54308b,0x54502b,0x545461,0x54546f,0x54547d,0x5454d5,0x545937,0x545945,0x545953,0x545cbc,0x559d65,0x559de0,0x559e6d,0x55a0a3,0x55a0e1,0x5623e9,0x56242b,0x5687ce,0x5687fc,0x568829,0x5688ac,0x56896d,0x568a2e,0x56e2a4,0x5740ba,0x59416b,0x59428b,0x5b3d80,0x6588f3,0x6589d5,0x658a49,0x658a81,0x65d954,0x65d96f,0x65d98a,0x65da74,0x66c841,0x66c8a8,0x66c8fb,0x66c950,0x685750,0x687d81,0x68a982,0x68c573,0x68d314,0x68d451,0x68e470,0x68ffa4,0x6b6120,0x6bbcef,0x6bbe2c,0x6c2176,0x6ded1b,0x705435,0x719480,0x71be88,0x71c086,0x745340,0x74539d];
// Functions of other modules that step the randomizer (their own import of
// it; REA decompile-all, 'randomizer_exref'), probed at their entry; image
// base 0x10000000, rebased to the loaded module. Labelled 'module:address'.
const MODULE_SITES = { 'scene.dll': [0x10013300,0x1002bca0,0x10031c70,0x100326a0,0x10032ca0,0x10032ee0,0x1004ec10,0x1005d850,0x10067680,0x1006ada0,0x10074170,0x1008d990,0x100b1e00,0x100bb110,0x100bb1b0,0x100bb2d0,0x100bbdd0,0x100bbe90,0x100bc1f0,0x100bc730,0x100c9d80,0x100cac20,0x100cb5c0,0x100cb850,0x100d8410,0x100e2dd0,0x100e3050,0x100ee4c0,0x100ef890,0x100efa40,0x100eff80,0x100f0090,0x100ff970,0x100ffb10], 'render.dll': [0x10011860,0x100127c0,0x10012b60,0x10012c50,0x10013470,0x100134f0,0x10014db0,0x10018590,0x100196e0,0x1004a2a0,0x1004a550],
  // Round H: the other modules whose functions read gembase's randomizer
  // import (randomizer_exref in REA decompile-all of ps.dll, features.dll,
  // app.dll, geometry.dll, Multiplayer.dll). pf.dll steps a generator of
  // its own (DAT_10023104) and audio.dll uses xRnd::std, so they stay out.
  // Round G charged 43,664 load steps to 'other' with these unprobed.
  'ps.dll': [0x100048c0,0x10006d70,0x100070d0,0x10007280,0x10007460,0x10007c30,0x100085e0,0x100086f0,0x10009c30],
  'features.dll': [0x100046c0,0x10005d10,0x10005ef0,0x1000bd60,0x1000be80,0x1000be90,0x10014540,0x1001b5d0,0x10020250,0x10021990,0x10024b20,0x10025fa0,0x100317c0,0x10035f10],
  'app.dll': [0x1000ead0,0x1000ec90],
  'geometry.dll': [0x100077d0,0x10007890],
  'Multiplayer.dll': [0x1001f360] };
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-rng.jsonl', 'w');
const nowPtr = ptr(0x87d090);
const now = () => { const q = nowPtr.readPointer(); return q.isNull() ? -1 : q.readU32(); };
// IAT 0x87d0d0 holds the address of the randomizer variable.
const RP = ptr(0x87d0d0).readPointer();
// The randomizer variable is gembase 0x1001d6c4; the synced object is
// gembase 0x1001dc14 (+0x550 from it) and xRnd::std 0x1001dc0c (+0x548)
// (docs/simulation.md 1.13). Only the synced object's counter is read: the
// variable points at std while rendering and inside 0x48f190 (a Periodic
// with its +4 flag set swaps it to std and back).
const synced = RP.add(0x550);
const obj = () => synced;
const count = () => { const o = obj(); return o.isNull() ? 0 : o.add(4).readU32(); };
const scn = Process.getModuleByName('scene.dll');
const nq = scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
let d = {}, last = '?', lastC = count(), calls = {}, hits = 0;
function settle() {
  const c = count();
  const dc = (c - lastC) >>> 0;
  if (dc > 0x1000000) { out.write(JSON.stringify({ ev: 'reset', t: now(), from: lastC, c, s: synced.readU32() }) + '\n'); lastC = c; return false; }
  if (c !== lastC) { d[last] = (d[last] || 0) + ((c - lastC) >>> 0); lastC = c; return true; }
  return false;
}
const bad = [];
for (const a of SITES) {
  const site = '0x' + a.toString(16);
  try {
    Interceptor.attach(ptr(a), function () {
      settle();
      last = site;
      if ((++hits & 15) === 0) {
        const ret = this.context.esp.readPointer(); // only meaningful at a function entry
        let r = '?';
        try { const bt = Thread.backtrace(this.context, Backtracer.FUZZY); r = bt.slice(0, 2).map(String).join('<'); } catch (e) { r = ret.toString(); }
        const c = calls[site] || (calls[site] = {});
        c[r] = (c[r] || 0) + 1;
      }
    });
  } catch (e) { bad.push(site + ':' + e); }
}
// Module functions are probed at entry and exit: their steps are charged
// to them, and what the caller (or anything unprobed) steps after they
// return goes to 'other', not to them. (Round F: charging everything up to
// the next probe to the last one put 16,871 load draws on render
// 0x100134f0, which itself made 216; tools/oracle/record_loaddraws.js.)
const enterExit = (site) => ({
  onEnter() { settle(); this.prev = last; last = site; },
  onLeave() { settle(); last = 'other'; },
});
for (const m in MODULE_SITES) {
  const mod = Process.findModuleByName(m);
  if (!mod) { bad.push(m + ': not loaded'); continue; }
  for (const a of MODULE_SITES[m]) {
    const site = m.split('.')[0] + ':0x' + a.toString(16);
    try {
      Interceptor.attach(mod.base.add(a - 0x10000000), enterExit(site));
    } catch (e) { bad.push(site + ':' + e); }
  }
}
// gembase's own xRnd exports step the generator for any module that calls
// them; each call is charged to the export and its caller.
const fmt = (p) => { const m = Process.findModuleByAddress(p); return m ? m.name.split('.')[0] + ':0x' + p.sub(m.base).add(m.name === 'Majesty2.exe' ? 0x400000 : 0x10000000).toString(16) : p.toString(); };
const gbx = Process.getModuleByName('gembase.dll').enumerateExports().filter((e) => e.type === 'function' && /xRnd/.test(e.name));
for (const e of gbx) {
  try {
    Interceptor.attach(e.address, {
      onEnter() { settle(); last = 'gembase:' + e.name + '<' + fmt(this.context.esp.readPointer()); },
      onLeave() { settle(); last = 'other'; },
    });
  } catch (x) { bad.push(e.name + ':' + x); }
}
let lastCall = 0, moved = false;
Interceptor.attach(nq, {
  onLeave() {
    settle();
    last = 'quant';
    const t = now();
    if (Object.keys(d).length) {
      out.write(JSON.stringify({ ev: 'q', t, c: lastC, s: obj().readU32(), d }) + '\n');
      d = {};
    }
    if (t - lastCall >= 10000) {
      lastCall = t;
      for (const s in calls) out.write(JSON.stringify({ ev: 'call', t, site: s, from: calls[s] }) + '\n');
      calls = {};
      out.flush();
    }
  },
});
send({ rng: obj().toString(), counter: lastC, sites: SITES.length, gembase: gbx.length, bad, t: now() });
