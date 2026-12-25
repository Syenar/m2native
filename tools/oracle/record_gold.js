// Record the player's treasury every 5 game seconds, in the line format of
// the port's `--siege` trace ({ev:"gold", t, g}), for the heroes-at-the-
// castle experiment (docs/playthrough.md "Bot or port"). Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-gold.jsonl. The treasury is the current
// player's Game::Kingdom (kingdom list SE_Get(0xacfeec), current kingdom
// 0x6549f0, lookup 0x654b60, as record_research.js reads it) +4, an f32.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-gold.jsonl', 'w');
const now = () => ptr(0x87d090).readPointer().readU32();
const nf = (a, r, args, abi) => new NativeFunction(ptr(a), r, args, abi, { exceptions: 'propagate' });
const curKd = nf(0x6549f0, 'pointer', [], 'mscdecl');
const seGet = new NativeFunction(ptr(0x87d79c).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const kingdomOf = nf(0x654b60, 'pointer', ['pointer', 'pointer'], 'thiscall');
const scn = Process.getModuleByName('scene.dll');
const nq = scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
let last = -1, err = 0;
Interceptor.attach(nq, {
  onLeave() {
    try {
      const t = now();
      if (last >= 0 && t - last < 5000) return;
      const k = kingdomOf(seGet(ptr(0xacfeec)), curKd());
      if (k.isNull()) return;
      last = t;
      out.write(JSON.stringify({ ev: 'gold', t, g: Math.round(k.add(4).readFloat() * 100) / 100 }) + '\n');
      out.flush();
    } catch (x) { if (err++ < 5) send({ gold_error: String(x) }); }
  }
});
send({ gold: 'recording' });
