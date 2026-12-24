// Record what happens to trade-post markers: which call removes a
// place_tradepost when a trade post is built on its site, and the
// marker's respawn after the post dies. Load in GameStateLevel (after
// background.js); build with the Kingdom Bot (exec.js: m2SetPlayerGold,
// m2KingdomAI 1) and kill the post with exec.js `bldhp tradepost 0`.
// Only reads memory.
//
// Hooks (REA, Majesty2.exe and scene.dll exports; docs/gaps.md row 208):
//   xEntity::Delete and eEntity::Destroy (scene.dll exports, found by
//     name): entity = first argument / ecx; the backtrace is kept as
//     Majesty2.exe return addresses, to name the caller statically.
//   eSpawn::DoSpawn (scene.dll export, behind the eEntity* conversion
//     and operator()): every new entity whose
//     name holds place_ or tradepost, with a backtrace.
//   SmartSpawn 0x567080 (cdecl: entity, time, delay; extender +0x18/+0x1c,
//     due at now + delay): TradepostsObserver 0x670430 calls it with
//     DAT_ad060c / DAT_ad063c after spawning place_tradepost at a dead
//     trade post on event 0x32e7.
//   Special zone search 0x672a50 (the Kingdom Bot's site search for
//     temples and trade posts: map zones whose id ends in "@<kind>"),
//     return value.
//
// Writes <tmp>/m2oracle-<pid>-tradepost.jsonl:
//   {ev:"spawn", t, e, name, pos, bt}
//   {ev:"delete"|"destroy", t, e, name, pos, bt}
//   {ev:"smart", t, e, name, time, delay, bt}   (raw f32 bits)
//   {ev:"site", t, r}
'use strict';
const MATCH = /place_|tradepost/i;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-tradepost.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const exe = Process.getModuleByName('Majesty2.exe');
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const pos = (e) => { try { return [e.add(0x54).readFloat(), e.add(0x58).readFloat()].map((v) => Math.round(v * 100) / 100); } catch (x) { return null; } };
const inExe = (p) => p.compare(exe.base) >= 0 && p.compare(exe.base.add(exe.size)) < 0;
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.FUZZY).filter(inExe).slice(0, 10).map((p) => p.toString()); } catch (e) { return []; } };
const exps = scn.enumerateExports().filter((x) => x.type === 'function');
const find = (s) => exps.filter((x) => x.name.indexOf(s) >= 0);
const found = [];
for (const x of find('?Delete@xEntity@@')) {
  found.push(x.name);
  Interceptor.attach(x.address, { onEnter(a) { const e = a[0]; const n = nameOf(e); if (MATCH.test(n || '')) log({ ev: 'delete', t: now(), e: e.toString(), name: n, pos: pos(e), arg: a[1].toInt32() & 0xff, bt: bt(this.context) }); } });
}
for (const x of find('?Destroy@eEntity@xEntity@@')) {
  found.push(x.name);
  Interceptor.attach(x.address, { onEnter() { const e = this.context.ecx; const n = nameOf(e); if (MATCH.test(n || '')) log({ ev: 'destroy', t: now(), e: e.toString(), name: n, pos: pos(e), bt: bt(this.context) }); } });
}
for (const x of find('?DoSpawn@eSpawn@xEntity@@')) {
  found.push(x.name);
  Interceptor.attach(x.address, { onEnter() { this.ctx = bt(this.context); }, onLeave(r) { const n = nameOf(r); if (MATCH.test(n || '')) log({ ev: 'spawn', t: now(), e: r.toString(), name: n, pos: pos(r), bt: this.ctx }); } });
}
Interceptor.attach(ptr(0x567080), {
  onEnter(a) {
    const e = a[0]; const n = nameOf(e);
    if (MATCH.test(n || '')) log({ ev: 'smart', t: now(), e: e.toString(), name: n, time: a[1].toUInt32(), delay: a[2].toUInt32(), bt: bt(this.context) });
  },
});
Interceptor.attach(ptr(0x672a50), { onLeave(r) { log({ ev: 'site', t: now(), r: r.toInt32() & 0xff }); } });
log({ ev: 'hooks', found });
send({ tradepost: 'recording', found });
