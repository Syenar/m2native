// Kingdom Bot run on 12_trade_posts (docs/gaps.md row 112): flags the bot
// raises, where heroes go, and the caravan's path and health. Load in
// GameStateLevel (after background.js). Only reads memory.
//
// eSpawn::DoSpawn (scene.dll export): every new entity whose name holds
// hero_, flag or caravan, with its position. Every 2 s: each tracked
// living caravan's position and Health extender (index 0xa0f118, as
// exec.js reads it: +0x1c current, +0x24 max). Every 5 s: each tracked
// hero's position and health.
//
// Writes <tmp>/m2oracle-<pid>-kairun.jsonl:
//   {ev:"spawn", t, e, name, pos}
//   {ev:"caravan", t, e, pos, hp, max}
//   {ev:"hero", t, e, name, pos, hp, max}
//   {ev:"gone", t, e, name}
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-kairun.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const scn = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const r2 = (v) => Math.round(v * 100) / 100;
const pos = (e) => { try { return [r2(e.add(0x54).readFloat()), r2(e.add(0x58).readFloat())]; } catch (x) { return null; } };
function ext(e, idxAddr) {
  const t = e.add(0xa0).readPointer();
  if (t.isNull()) return ptr(0);
  const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
  const i = ptr(idxAddr).readU32();
  if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
  return b.add(4 * i).readPointer();
}
const HEALTH = 0xa0f118;
const hp = (e) => { try { const h = ext(e, HEALTH); return h.isNull() ? [null, null] : [r2(h.add(0x1c).readFloat()), r2(h.add(0x24).readFloat())]; } catch (x) { return [null, null]; } };
const MATCH = /hero_|flag|caravan/i;
const tracked = new Map();
for (const x of scn.enumerateExports().filter((x) => x.type === 'function' && x.name.indexOf('?DoSpawn@eSpawn@xEntity@@') >= 0)) {
  Interceptor.attach(x.address, {
    onLeave(r) {
      const n = nameOf(r);
      if (!n || !MATCH.test(n)) return;
      log({ ev: 'spawn', t: now(), e: r.toString(), name: n, pos: pos(r) });
      if (/hero_|caravan/i.test(n)) tracked.set(r.toString(), n);
    },
  });
}
function sample(filter, ev) {
  for (const [k, n] of tracked) {
    if (!filter(n)) continue;
    const e = ptr(k);
    if (nameOf(e) !== n) { tracked.delete(k); log({ ev: 'gone', t: now(), e: k, name: n }); continue; }
    const [h, m] = hp(e);
    if (h !== null && h <= 0) { tracked.delete(k); log({ ev: 'gone', t: now(), e: k, name: n, hp: h }); continue; }
    log({ ev, t: now(), e: k, name: n, pos: pos(e), hp: h, max: m });
  }
}
setInterval(() => sample((n) => /caravan/i.test(n), 'caravan'), 2000);
setInterval(() => sample((n) => /^hero_/i.test(n), 'hero'), 5000);
