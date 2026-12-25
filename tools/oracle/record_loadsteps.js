// Charge every step of the synced generator to the instruction that loaded
// the generator pointer just before it, in every module, so the level-load
// steps that record_rng.js put on 'other' (43,664 on single_03, round G)
// get a site (docs/missions.md §8.2, gaps row 105).
//
// The readers come from a static list built with REA (round 15): for each
// game module that imports gembase's ?randomizer@xRnd@@3PAVeRandomizer@1@A
// (inspect_pe_imports), every instruction that loads the import slot, from
// REA xrefs on the slot cross-checked with search_bytes for `A1 disp32`
// (mov eax, [slot]) and `8B /r disp32`, mod 00 rm 101 (mov r32, [slot]);
// all xrefs were such movs. gembase never addresses the variable by VA.
// No runtime scanning: two runs that scanned at run time (round 14, pids
// 26780 and 7140) made the game exit. Before each probe goes in, the bytes
// at the address are checked against the expected opcode and slot (rebased
// if the module moved); a mismatch is skipped and reported in 'bad'.
// The LCG is inlined after every load, so the steps between one probe and
// the next are charged to the earlier one; a step after NextQuant and
// before any probe goes to 'quant'. No hardware watchpoint (one crashed the
// game during a mission load, record_rng.js).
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
// The variable itself (its export; the exe's IAT slot 0x87d0d0 holds the same
// address).
const RP = gem.findExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A') || ptr(0x87d0d0).readPointer();
// The synced object is the variable + 0x550 (+0 state, +4 counter); the
// variable points at xRnd::std (+0x548) while rendering (record_rng.js).
const synced = RP.add(0x550);
const count = () => synced.add(4).readU32();

// [module, preferred base, slot VA, sites]: each site is the offset from
// the base in hex, with a trailing 'a' for `A1 disp32` (5 bytes), else
// `8B modrm disp32` (6 bytes). Majesty2.exe: 121 sites in procedures plus
// 0x4e26d0, 0x5b3d80 and 0x685750, which REA decodes as mov eax,[0x87d0d0]
// but puts in no procedure (data-referenced entries).
const LIST = [
  ['Majesty2.exe', 0x400000, 0x87d0d0, 'a949 11dd3a 11e03 13daba 140d6a 14199a 14345a 148c7a 14b15a 14dd5a 14ef7a 1b47fa 1c978a 1ca13 21b93 21bb3a 39fbf 3a009 3a02a 3a045a 62a7aa 62a9da 62b62a 62b85a 62d63a 62d86 7682ba 76a0d 76a90a 76b3c 8f1a2a 8f20b 8f6daa 8f960 9e3dba 9fd52 9fddfa 9fe35 a91c5a b63fea b68c5 b6ab2a b6e6b bae60 bae90 c7bc5a c87b8a e26d0a e64c8a f7bd0 104afb 117726 1177e3a 117852 118193a 11dc95 127dfc 12c0b3 12de71a 12dfcba 12e017a 135edca 141356 14302ea 14305aa 14308ba 14502ba 145461 14546f 14547da 1454d5a 145937 145945 145953a 145cbc 159d65a 159de0 159e6da 15a0a3a 15a0e1 1623e9 16242ba 1687ce 1687fca 168829 1688ac 16896da 168a2e 16e2a4a 1740baa 19416ba 19428ba 1b3d80a 2588f3a 2589d5 258a49a 258a81 25d954 25d96f 25d98aa 25da74 26c841a 26c8a8 26c8fb 26c950a 285750a 287d81a 28a982 28c573a 28d314a 28d451 28e470a 28ffa4 2b6120a 2bbcefa 2bbe2c 2c2176 2ded1ba 305435 319480 31be88 31c086 345340a 34539da'],
  ['scene.dll', 0x10000000, 0x10119534, '1330aa 2bd76a 2be04 31cb9a 31cd8 31d02a 326d9a 326f5a 3270d 3279ca 32bd7 32bf1 32cb8a 32d2ba 32ef2a 4ed81 5d898a 5d8b3 5d917a 6770a 6adec 742eba 74305 74320a 74404 8d99ca b1e6aa bb112a bb1b1a bb334 bbe00a bbe41 bbf7a bc239a bc271 bc28c bc543a bc57f bc5cd bc664 bc6b2 bc740a bc85a bc86ea c9d9a c9db0a cac96a cace2 cb67f cb997 d855c e2dd3a e3072a ee4c3a ee4e2a ef90fa efb14 effa2a effbc f00f0 f010d ffa34 ffb64'],
  ['render.dll', 0x10000000, 0x100643b0, '11896a 1193c 12953 129a5 12c18 12e64a 1347da 13502a 185d5 18616 18662 19732 4a301 4a61d'],
  ['features.dll', 0x10000000, 0x1003c354, '4773 47cfa 481a 48bca 491c 4968 4987a 49a1a 4a0e 4ac0 4b72a 4bf2 4c3e 5e30a 60ce be07 bf23a 1454aa 1b614 202ad 21a0aa 24cf5 26037 26083a 317f5 35f26'],
  ['ps.dll', 0x10000000, 0x1000b188, '48c0a 6e39a 6e7e 70da 72e6 7475 7ce0 7ed5 815c 8395a 8454 85e1a 8789 9cb0 9e3d'],
  ['features.ed.dll', 0x10000000, 0x100102d4, '3e03 4100 4950 49c4 4a54a 4aaf 4fdfa 50b8 5649 56ff 57b9a 5851 614e 61eba 628e 631e a287a'],
  ['app.dll', 0x10000000, 0x1001a45c, 'ead3a ecb2a ecd1a ecf4a ed0ea edbfa ee5e eea6'],
  ['editor.dll', 0x10000000, 0x100596ec, '25e28 25fab 25ff8a 4d8dca 4d8f6 4d911a'],
  ['geometry.dll', 0x10000000, 0x10021178, '77d4 7892'],
  ['traceable.dll', 0x10000000, 0x1000d0fc, 'b52f b768'],
  ['Multiplayer.dll', 0x10000000, 0x1006e370, '1f3a0'],
];

const readers = [];
const by = {};
const bad = [];
for (const [name, pref, slotVa, list] of LIST) {
  const mod = Process.findModuleByName(name);
  if (!mod) continue;
  const slot = mod.base.add(slotVa - pref).toUInt32();
  for (const tok of list.split(' ')) {
    const a1 = tok.endsWith('a');
    const off = parseInt(a1 ? tok.slice(0, -1) : tok, 16);
    const at = mod.base.add(off);
    const site = name.split('.').slice(0, -1).join('.') + ':0x' + (pref + off).toString(16);
    let ok = false;
    try {
      ok = a1 ? at.readU8() === 0xa1 && at.add(1).readU32() === slot
        : at.readU8() === 0x8b && (at.add(1).readU8() & 0xc7) === 0x05 && at.add(2).readU32() === slot;
    } catch (e) { ok = false; }
    if (ok) { readers.push([at, site]); by[name] = (by[name] || 0) + 1; } else bad.push(site + ':bytes');
  }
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
out.write(JSON.stringify({ ev: 'candidates', n: readers.length, by, bad }) + '\n');
out.flush();
// Set <tmp>/m2oracle-<pid>-loadsteps-scan.txt to "1" to check the list
// without probing.
let scanOnly = false;
try { scanOnly = File.readAllText(dir + '/m2oracle-' + Process.id + '-loadsteps-scan.txt').trim() === '1'; } catch (e) { /* probe */ }
for (const [at, site] of scanOnly ? [] : readers) {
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
