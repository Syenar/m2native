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
out.write(JSON.stringify({ ev: 'start', frida: Frida.version }) + '\n');
out.flush();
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
out.write(JSON.stringify({ ev: 'var', at: RP.toString(), c: count() }) + '\n');
out.flush();

// [module, preferred base, slot VA, sites]: each site is the offset from
// the base in hex, with a trailing 'x' for `A1 disp32` (5 bytes), else
// `8B modrm disp32` (6 bytes). Majesty2.exe: 121 sites in procedures plus
// 0x4e26d0, 0x5b3d80 and 0x685750, which REA decodes as mov eax,[0x87d0d0]
// but puts in no procedure (data-referenced entries).
const LIST = [
  ['Majesty2.exe', 0x400000, 0x87d0d0, 'a949 11dd3x 11e03 13dabx 140d6x 14199x 14345x 148c7x 14b15x 14dd5x 14ef7x 1b47fx 1c978x 1ca13 21b93 21bb3x 39fbf 3a009 3a02a 3a045x 62a7ax 62a9dx 62b62x 62b85x 62d63x 62d86 7682bx 76a0d 76a90x 76b3c 8f1a2x 8f20b 8f6dax 8f960 9e3dbx 9fd52 9fddfx 9fe35 a91c5x b63fex b68c5 b6ab2x b6e6b bae60 bae90 c7bc5x c87b8x e26d0x e64c8x f7bd0 104afb 117726 1177e3x 117852 118193x 11dc95 127dfc 12c0b3 12de71x 12dfcbx 12e017x 135edcx 141356 14302ex 14305ax 14308bx 14502bx 145461 14546f 14547dx 1454d5x 145937 145945 145953x 145cbc 159d65x 159de0 159e6dx 15a0a3x 15a0e1 1623e9 16242bx 1687ce 1687fcx 168829 1688ac 16896dx 168a2e 16e2a4x 1740bax 19416bx 19428bx 1b3d80x 2588f3x 2589d5 258a49x 258a81 25d954 25d96f 25d98ax 25da74 26c841x 26c8a8 26c8fb 26c950x 285750x 287d81x 28a982 28c573x 28d314x 28d451 28e470x 28ffa4 2b6120x 2bbcefx 2bbe2c 2c2176 2ded1bx 305435 319480 31be88 31c086 345340x 34539dx'],
  ['scene.dll', 0x10000000, 0x10119534, '1330ax 2bd76x 2be04 31cb9x 31cd8 31d02x 326d9x 326f5x 3270d 3279cx 32bd7 32bf1 32cb8x 32d2bx 32ef2x 4ed81 5d898x 5d8b3 5d917x 6770a 6adec 742ebx 74305 74320x 74404 8d99cx b1e6ax bb112x bb1b1x bb334 bbe00x bbe41 bbf7a bc239x bc271 bc28c bc543x bc57f bc5cd bc664 bc6b2 bc740x bc85a bc86ex c9d9a c9db0x cac96x cace2 cb67f cb997 d855c e2dd3x e3072x ee4c3x ee4e2x ef90fx efb14 effa2x effbc f00f0 f010d ffa34 ffb64'],
  ['render.dll', 0x10000000, 0x100643b0, '11896x 1193c 12953 129a5 12c18 12e64x 1347dx 13502x 185d5 18616 18662 19732 4a301 4a61d'],
  ['features.dll', 0x10000000, 0x1003c354, '4773 47cfx 481a 48bcx 491c 4968 4987x 49a1x 4a0e 4ac0 4b72x 4bf2 4c3e 5e30x 60ce be07 bf23x 1454ax 1b614 202ad 21a0ax 24cf5 26037 26083x 317f5 35f26'],
  ['ps.dll', 0x10000000, 0x1000b188, '48c0x 6e39x 6e7e 70da 72e6 7475 7ce0 7ed5 815c 8395x 8454 85e1x 8789 9cb0 9e3d'],
  ['features.ed.dll', 0x10000000, 0x100102d4, '3e03 4100 4950 49c4 4a54x 4aaf 4fdfx 50b8 5649 56ff 57b9x 5851 614e 61ebx 628e 631e a287x'],
  ['app.dll', 0x10000000, 0x1001a45c, 'ead3x ecb2x ecd1x ecf4x ed0ex edbfx ee5e eea6'],
  ['editor.dll', 0x10000000, 0x100596ec, '25e28 25fab 25ff8x 4d8dcx 4d8f6 4d911x'],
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
    const a1 = tok.endsWith('x');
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
