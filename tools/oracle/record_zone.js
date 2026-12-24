// Record AttackEntityInZone (zone attack orders, e.g. single_02's wolves):
// every re-pick, every reaction to a hitter and every keep-or-switch
// answer of the running AttackEntity. Load in GameStateLevel together with
// record_siege.js, record_combat.js and record_town.js. Only reads memory.
//
// Hooks (REA decompile-all of Majesty2.exe, docs/missions.md §8.1.1):
//   Process 0x50aa30 (ecx = zone task): status; target at +0x1e8 (its
//     AttackEntity sub-task at +0x3c, target +0x1ac); owner at +0x28.
//   Re-pick 0x50a900 (ecx = zone task): returns 1 when a target was set.
//   React 0x50ac70 (ecx = zone task, arg = hitter).
//   Keep-or-switch 0x50c4d0 (ecx = AttackEntity, arg = hitter): true keeps
//     the current target; its distance rule is skipped when the byte
//     0x4c0280(owner)+0x32 (the Behaviour extender) is set.
//
// Writes <tmp>/m2oracle-<pid>-zone.jsonl:
//   {ev:"pick", t, e, name, ok, from, to, toName}
//   {ev:"end", t, e, st, tgt, tgtName}       (Process returned != 1)
//   {ev:"react", t, e, a, aName, aPos, tgt, tgtName, after, afterName}
//   {ev:"keep", t, e, a, aName, cur, curName, keep, f32}
//   {ev:"lost", t, e, name, tgt, tgtName, d}   (pursuit sub-task failed)
//   {ev:"ae", t, e, name, st, tgt, tgtName}    (AttackEntity != 1)
//
// Lost pursuit: AttackEntity::Process 0x50c790 (ecx = task) runs its
// sub-task (+4); when the pursuit sub-task (+0x3c) returns 2 it builds a
// notify (0x4b8c90, owner at +8), sends it with the target through
// 0x50d020 (flags 0x45), counts a stat (0x680820) and sets +0x17e so the
// next Process starts a new approach: the task itself stays at 1. The
// lost events and the following picks show whether the zone keeps the
// same target.
'use strict';
const MATCH = /wolf|skeleton|minotaur/i;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-zone.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);

const at = (va) => ptr(va);
const sc = Process.getModuleByName('scene.dll');
let qc = null;
Interceptor.attach(sc.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const pos = (e) => { try { return [e.add(0x54).readFloat(), e.add(0x58).readFloat()].map((v) => Math.round(v * 10) / 10); } catch (x) { return null; } };
const rd = (p, o) => { try { return p.add(o).readPointer(); } catch (e) { return ptr(0); } };
const owner = (task) => rd(task, 0x28);
const tgt = (zone) => rd(zone, 0x1e8);

// 0x4c0280: the Behaviour extender, entity +0xa0 -> +0x14 vector at the
// index in 0xa0ec38 (0x4151d0, set once the game runs).
function behaviour(e) {
  try {
    const idx = at(0xa0ec38).readU32();
    const t = e.add(0xa0).readPointer();
    if (t.isNull()) return null;
    const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
    if (b.isNull() || idx >= end.sub(b).toInt32() >> 2) return null;
    const x = b.add(idx * 4).readPointer();
    return x.isNull() ? null : x;
  } catch (e) { return null; }
}

Interceptor.attach(at(0x50a900), {
  onEnter() { this.z = this.context.ecx; this.o = owner(this.z); this.ok = MATCH.test(nameOf(this.o) || ''); if (this.ok) this.from = tgt(this.z); },
  onLeave(r) {
    if (!this.ok) return;
    const to = tgt(this.z);
    log({ ev: 'pick', t: now(), e: this.o.toString(), name: nameOf(this.o), ok: r.toInt32() & 0xff, from: this.from.toString(), to: to.toString(), toName: nameOf(to), toPos: to.isNull() ? null : pos(to), me: pos(this.o) });
  },
});
Interceptor.attach(at(0x50aa30), {
  onEnter() { this.z = this.context.ecx; },
  onLeave(r) {
    const st = r.toInt32();
    if (st === 1) return;
    const o = owner(this.z);
    const n = nameOf(o);
    if (!MATCH.test(n || '')) return;
    const t = tgt(this.z);
    log({ ev: 'end', t: now(), e: o.toString(), name: n, st, tgt: t.toString(), tgtName: nameOf(t) });
  },
});
Interceptor.attach(at(0x50ac70), {
  onEnter(a) {
    this.z = this.context.ecx; this.o = owner(this.z); this.n = nameOf(this.o); this.ok = MATCH.test(this.n || '');
    if (!this.ok) return;
    this.a = a[0]; this.cur = tgt(this.z);
  },
  onLeave() {
    if (!this.ok) return;
    const after = tgt(this.z);
    log({ ev: 'react', t: now(), e: this.o.toString(), name: this.n, a: this.a.toString(), aName: nameOf(this.a), aPos: this.a.isNull() ? null : pos(this.a), me: pos(this.o), tgt: this.cur.toString(), tgtName: nameOf(this.cur), after: after.toString(), afterName: nameOf(after) });
  },
});
Interceptor.attach(at(0x50c4d0), {
  onEnter(a) {
    this.t = this.context.ecx; this.o = owner(this.t); this.n = nameOf(this.o); this.ok = MATCH.test(this.n || '');
    if (!this.ok) return;
    this.a = a[0]; this.cur = rd(this.t, 0x1ac);
    let f = null;
    try { const x = behaviour(this.o); f = x ? x.add(0x32).readU8() : null; } catch (e) { f = 'err'; }
    this.f = f;
    this.bo = (() => { try { return this.t.add(0x180).readU32(); } catch (e) { return null; } })();
  },
  onLeave(r) {
    if (!this.ok) return;
    log({ ev: 'keep', t: now(), e: this.o.toString(), name: this.n, a: this.a.toString(), aName: nameOf(this.a), cur: this.cur.toString(), curName: nameOf(this.cur), keep: r.toInt32() & 0xff, f32: this.f, blackout: this.bo });
  },
});
Interceptor.attach(at(0x50d020), {
  onEnter(a) {
    const o = rd(this.context.ecx, 8);
    const n = nameOf(o);
    if (!MATCH.test(n || '')) return;
    const t = a[0];
    const p = pos(o), q = t.isNull() ? null : pos(t);
    log({ ev: 'lost', t: now(), e: o.toString(), name: n, tgt: t.toString(), tgtName: nameOf(t), me: p, tgtPos: q, d: p && q ? Math.round(Math.hypot(p[0] - q[0], p[1] - q[1]) * 10) / 10 : null });
  },
});
Interceptor.attach(at(0x50c790), {
  onEnter() { this.t = this.context.ecx; },
  onLeave(r) {
    const st = r.toInt32();
    if (st === 1) return;
    const o = owner(this.t);
    const n = nameOf(o);
    if (!MATCH.test(n || '')) return;
    const t = rd(this.t, 0x1ac);
    log({ ev: 'ae', t: now(), e: o.toString(), name: n, st, tgt: t.toString(), tgtName: nameOf(t) });
  },
});
send({ zone: 'recording' });
