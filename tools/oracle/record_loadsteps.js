// Charge every step of the synced generator to the instruction that loaded
// the generator pointer just before it, in every module, so the level-load
// steps that record_rng.js put on 'other' (43,664 on single_03, round G)
// get a site (docs/missions.md §8.2, gaps row 105).
//
// record_rng.js probes the exe's 126 readers that REA xrefs lists and the
// module functions of the decompile-all output. This script instead finds
// the readers at run time: for each loaded module that imports gembase's
// randomizer variable it scans the module's code for the import slot's
// address (`mov r32, [slot]`, 8B /r with a disp32, or `mov eax, [slot]`,
// A1) and probes each such instruction; gembase's own code is scanned for
// the variable's address itself. The LCG is inlined after every load, so
// the steps between one probe and the next are charged to the earlier one;
// a step after NextQuant and before any probe goes to 'quant'. No hardware
// watchpoint (one crashed the game during a mission load, record_rng.js).
//
// Load right after attaching, before startmission.js. Only reads memory.
// Lines of <tmp>/m2oracle-<pid>-loadsteps.jsonl:
//   {ev:"sites", n, bad, by:{module:n}}   once, the probed readers
//   {ev:"q", t, c, d:{site:n}}            each quant whose counter moved
//                                         (site = module:address of the load)
//   {ev:"reset", t, from, c}              the counter was set back (seeding)
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-loadsteps.jsonl', 'w');
const nowPtr = ptr(0x87d090);
const now = () => { const q = nowPtr.readPointer(); return q.isNull() ? -1 : q.readU32(); };
const gem = Process.getModuleByName('gembase.dll');
const varExp = gem.enumerateExports().find((e) => e.type === 'variable' && /randomizer/i.test(e.name));
const RP = varExp ? varExp.address : ptr(0x87d0d0).readPointer();
// The synced object is the variable + 0x550 (+0 state, +4 counter); the
// variable points at xRnd::std (+0x548) while rendering (record_rng.js).
const synced = RP.add(0x550);
const count = () => synced.add(4).readU32();
const fmt = (p) => {
  const m = Process.findModuleByAddress(p);
  return m ? m.name.split('.')[0] + ':0x' + p.sub(m.base).add(m.name === 'Majesty2.exe' ? 0x400000 : 0x10000000).toString(16) : p.toString();
};
const le = (p) => { const v = p.toUInt32(); return [0, 8, 16, 24].map((s) => ('0' + ((v >>> s) & 0xff).toString(16)).slice(-2)).join(' '); };

// The instruction that loads `target` as a dword at `at` (its disp32):
// only `A1 disp32` (mov eax, [disp32]) and `8B modrm disp32` with mod 00,
// rm 101 (mov r32, [disp32]). Round 14's first version also took any
// `mov` whose operands named the address and the game exited while the
// probes went in (pid 26780), so the match is now by bytes.
function readerAt(at, target) {
  const b1 = at.sub(1).readU8();
  if (b1 === 0xa1) return at.sub(1);
  const op = at.sub(2).readU8();
  if (op === 0x8b && (b1 & 0xc7) === 0x05) return at.sub(2);
  return null;
}

const readers = [];
const by = {};
function scan(mod, target) {
  for (const r of mod.enumerateRanges('r-x')) {
    let hits = [];
    try { hits = Memory.scanSync(r.base, r.size, le(target)); } catch (e) { continue; }
    for (const hit of hits) {
      if (hit.address.sub(2).compare(r.base) < 0) continue;
      const at = readerAt(hit.address, target);
      if (at) { readers.push(at); by[mod.name] = (by[mod.name] || 0) + 1; }
    }
  }
}
// Only the game's own modules (its folder): round 14's second run (pid
// 7140) exited during the scan itself, before the candidates were
// written, with every loaded module scanned (system DLLs and Frida's agent
// included). Untested since.
const gameDir = Process.getModuleByName('Majesty2.exe').path.replace(/[^\\/]+$/, '').toLowerCase();
for (const mod of Process.enumerateModules().filter((m) => m.path.toLowerCase().startsWith(gameDir))) {
  if (mod.name === 'gembase.dll') { scan(mod, RP); continue; }
  let imps = [];
  try { imps = mod.enumerateImports().filter((i) => i.type === 'variable' && /randomizer/i.test(i.name) && i.slot); } catch (e) { continue; }
  for (const i of imps) scan(mod, i.slot);
}

let d = {}, last = 'start', lastC = count();
function settle() {
  const c = count();
  const dc = (c - lastC) >>> 0;
  if (dc > 0x1000000) { out.write(JSON.stringify({ ev: 'reset', t: now(), from: lastC, c }) + '\n'); lastC = c; return; }
  if (dc) { d[last] = (d[last] || 0) + dc; lastC = c; }
}
// The candidates go to the file before any probe goes in, then each probe
// is logged as it goes in, so a crash shows where.
out.write(JSON.stringify({ ev: 'candidates', n: readers.length, by, at: readers.map(fmt) }) + '\n');
out.flush();
const bad = [];
// Set <tmp>/m2oracle-<pid>-loadsteps-scan.txt to scan without probing.
let scanOnly = false;
try { scanOnly = File.readAllText(dir + '/m2oracle-' + Process.id + '-loadsteps-scan.txt').trim() === '1'; } catch (e) { /* probe */ }
for (const at of scanOnly ? [] : readers) {
  const site = fmt(at);
  out.write(JSON.stringify({ ev: 'attach', site }) + '\n');
  out.flush();
  try { Interceptor.attach(at, function () { settle(); last = site; }); } catch (e) { bad.push(site + ':' + e); }
}
const nq = Process.getModuleByName('scene.dll').getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
Interceptor.attach(nq, {
  onLeave() {
    settle();
    last = 'quant';
    if (Object.keys(d).length) {
      out.write(JSON.stringify({ ev: 'q', t: now(), c: lastC, d }) + '\n');
      out.flush();
      d = {};
    }
  },
});
out.write(JSON.stringify({ ev: 'sites', n: readers.length, bad, by }) + '\n');
out.flush();
send({ loadsteps: readers.length, bad: bad.length, by, counter: lastC, t: now() });
