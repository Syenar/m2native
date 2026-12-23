// Record a mission's fights at the scale of the whole map: every entity with
// a Health extender as it appears and goes, the castle's health, and a
// snapshot of every living one every 5 game seconds (docs/missions.md §8).
// Load in GameStateLevel after unpause.js (with record_quests.js closing the
// boxes, and record_combat.js for the single hits). Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-siege.jsonl (game time `t` in ms):
//   {ev:"new", t, id, n, x, y, hp, max, lvl}   an entity with Health first seen
//   {ev:"gone", t, id, n, x, y, hp}            no longer in the scene list
//   {ev:"dead", t, id, n, x, y}                its health reached 0
//   {ev:"castle", t, hp, max}                  the player's castle (0x63e810),
//                                              each change
//   {ev:"snap", t, u:[[id, n, x, y, hp, max, lvl], ...]}  every 5 s
// The scene's entity list is eScene::the +0x34..+0x38 (as 0x430b90 walks it);
// entity +0x54 position, +0x84 raw name; Health extender +0x1c value, +0x24
// max; Level extender +0x1c level (exec.js, record_combat.js).
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-siege.jsonl', 'w');
const now = () => ptr(0x87d090).readPointer().readU32();
const HEALTH = 0xa0f118, LEVEL = 0xa12a0c;
const scn = Process.getModuleByName('scene.dll');
const theExp = scn.enumerateExports().find((x) => x.type === 'variable' && x.name.indexOf('?the@eScene@xScene@@') === 0);
const thePtr = theExp ? theExp.address : null;
const castleFn = new NativeFunction(ptr(0x63e810), 'pointer', [], 'mscdecl', { exceptions: 'propagate' });
const nq = scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
const stdString = (s) => { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; } };
const nameOf = (e) => stdString(e.add(0x84));
function ext(e, idxAddr) {
  const t = e.add(0xa0).readPointer();
  if (t.isNull()) return ptr(0);
  const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
  const i = ptr(idxAddr).readU32();
  if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
  return b.add(4 * i).readPointer();
}
const r1 = (v) => Math.round(v * 100) / 100;
function info(e) {
  const h = ext(e, HEALTH);
  if (h.isNull()) return null;
  const l = ext(e, LEVEL);
  return { id: e.toString(), n: nameOf(e), x: r1(e.add(0x54).readFloat()), y: r1(e.add(0x58).readFloat()), hp: r1(h.add(0x1c).readFloat()), max: r1(h.add(0x24).readFloat()), lvl: l.isNull() ? 0 : l.add(0x1c).readS32() };
}
function entities() {
  const s = thePtr.readPointer();
  if (s.isNull()) return [];
  const b = s.add(0x34).readPointer(), e = s.add(0x38).readPointer();
  const n = b.isNull() ? 0 : e.sub(b).toInt32() >> 2;
  const v = [];
  for (let i = 0; i < n; i++) { const p = b.add(4 * i).readPointer(); if (!p.isNull()) v.push(p); }
  return v;
}
const emit = (o) => out.write(JSON.stringify(o) + '\n');
const known = new Map(); // id -> last info
let lastSnap = -1, castleHp = null, flushAt = 0, err = 0;
Interceptor.attach(nq, {
  onLeave() {
    try {
      const t = now();
      const seen = new Set();
      for (const e of entities()) {
        const k = e.toString();
        seen.add(k);
        let i = known.get(k);
        if (i === undefined) {
          i = info(e);
          known.set(k, i);
          if (i) emit(Object.assign({ ev: 'new', t }, i));
          continue;
        }
        if (!i) continue;
        const h = ext(e, HEALTH);
        const hp = h.isNull() ? 0 : h.add(0x1c).readFloat();
        if (hp <= 0 && i.hp > 0) emit({ ev: 'dead', t, id: k, n: i.n, x: r1(e.add(0x54).readFloat()), y: r1(e.add(0x58).readFloat()) });
        i.hp = hp;
      }
      for (const [k, i] of known) {
        if (!seen.has(k)) { if (i) emit({ ev: 'gone', t, id: k, n: i.n, x: i.x, y: i.y, hp: r1(i.hp) }); known.delete(k); }
      }
      const c = castleFn();
      if (!c.isNull()) {
        const h = ext(c, HEALTH);
        if (!h.isNull()) {
          const hp = r1(h.add(0x1c).readFloat());
          if (hp !== castleHp) { castleHp = hp; emit({ ev: 'castle', t, hp, max: r1(h.add(0x24).readFloat()) }); }
        }
      }
      if (lastSnap < 0 || t - lastSnap >= 5000) {
        lastSnap = t;
        const u = [];
        for (const e of entities()) { const i = info(e); if (i && i.hp > 0) u.push([i.id, i.n, i.x, i.y, i.hp, i.max, i.lvl]); }
        emit({ ev: 'snap', t, u });
      }
      if (t >= flushAt) { out.flush(); flushAt = t + 5000; }
    } catch (x) { if (err++ < 5) send({ siege_error: String(x) }); }
  }
});
send({ siege: 'recording', scene: thePtr ? thePtr.toString() : null });
