// Record target scoring, bounty payouts, purchase needs, safety-field
// emissions and sensor refreshes in Majesty2.exe. DRAFT, not run.
// Only reads memory. See docs/gameplay.md section 8.3.
//
// Writes one JSON object per line to <tmp>/m2oracle-<pid>-targets.jsonl;
// floats are raw u32 bits, pointers are hex strings:
//   {ev:"allure", tm, tmVt, id, owner, cand, score, ownerPos:[x,y], candPos:[x,y]}
//       after Task::Evaluate stored a candidate's score (0x427052);
//       tmVt 0x88e330 hero, 0x88e448 hero-monster, 0x88e07c peasant, 0x88dfc4 taxer
//   {ev:"danger", level, danger}        0x4c1d94: st(danger) and the int level
//   {ev:"dangerT", t}                   0x4c1da8: t = st(danger_1*danger/level)
//   {ev:"payout0", target, total}       0x598556: attack pool before recipients
//   {ev:"payout", n, amount}            0x5985c3: amount split over n slots
//   {ev:"needs", purchaser, levels:[21], limits:[21], desired:[21], pairs:[[bits,type]...]}
//   {ev:"shares", purchaser, actual:[21]}           0x4fb8d0 result
//   {ev:"emit", field, kingdom, pos:[x,y], r, power, own, W, H, cw, ch, nx, ny}
//   {ev:"sensor", sensor, view, lists:[[...],[...],[...],[...]]}  (capped)
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-targets.jsonl', 'w');
const exe = Process.enumerateModules()[0].base;
const at = (va) => exe.add(va - 0x400000);
const u = (p) => p.readU32();
const us = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readU32()); return a; };
const is = (p, n) => { const a = []; for (let i = 0; i < n; i++) a.push(p.add(4 * i).readS32()); return a; };
const ptrs = (b, e) => { const a = []; for (let p = b; p.compare(e) < 0; p = p.add(4)) a.push(p.readPointer().toString()); return a; };
const emit = (o) => out.write(JSON.stringify(o) + '\n');
const SENSOR_CAP = 20000;
let sensorLines = 0;

// Task::Evaluate, right after `fstp [esp+0x1c]` (0x427052). Relocates
// `test esi,esi; mov eax,[ebp]` (5 bytes). [esp+0x14] = target manager,
// [esp+0x18] = task id (C string literal), [esp+0x1c] = st(score), [ebp] = candidate.
Interceptor.attach(at(0x427056), function () {
  const sp = this.context.esp;
  const tm = sp.add(0x14).readPointer();
  const idp = sp.add(0x18).readPointer();
  const cand = this.context.ebp.readPointer();
  const owner = tm.add(4).readPointer();
  emit({
    ev: 'allure', tm: tm.toString(), tmVt: u(tm), id: idp.readCString(),
    owner: owner.toString(), cand: cand.toString(), score: u(sp.add(0x1c)),
    ownerPos: owner.isNull() ? null : us(owner.add(0x54), 2),
    candPos: cand.isNull() ? null : us(cand.add(0x54), 2),
  });
});

// HeroTargetManager danger term internals (5-byte calls to 0x4c12f0).
Interceptor.attach(at(0x4c1d94), function () {
  const sp = this.context.esp;
  emit({ ev: 'danger', level: sp.add(4).readS32(), danger: u(sp.add(0xc)) });
});
Interceptor.attach(at(0x4c1da8), function () {
  emit({ ev: 'dangerT', t: u(this.context.esp.add(0xc)) });
});

// OrderFlag death payout 0x5984e0.
Interceptor.attach(at(0x598556), function () {
  const sp = this.context.esp;
  emit({ ev: 'payout0', target: sp.readPointer().toString(), total: u(sp.add(0x1c)) });
});
Interceptor.attach(at(0x5985c3), function () {
  const sp = this.context.esp;
  const vec = sp.readPointer();
  const b = vec.add(4).readPointer(), e = vec.add(8).readPointer();
  emit({ ev: 'payout', n: b.isNull() ? 0 : e.sub(b).toInt32() / 4, amount: u(sp.add(4)) });
});

// Purchaser needs 0x4fbce0 (ecx = Purchaser, [esp+4] = out vector).
Interceptor.attach(at(0x4fbce0), {
  onEnter() { this.p = this.context.ecx; this.v = this.context.esp.add(4).readPointer(); },
  onLeave() {
    const b = this.v.add(4).readPointer(), e = this.v.add(8).readPointer();
    const pairs = [];
    for (let p = b; !p.isNull() && p.compare(e) < 0; p = p.add(8)) pairs.push([u(p), p.add(4).readS32()]);
    emit({
      ev: 'needs', purchaser: this.p.toString(), levels: is(this.p.add(4), 21),
      limits: is(this.p.add(0x58), 21), desired: us(this.p.add(0xac), 21), pairs,
    });
  },
});
// Actual shares 0x4fb8d0: returns the 21-float vector in eax.
Interceptor.attach(at(0x4fb8d0), {
  onEnter() { this.p = this.context.ecx; },
  onLeave(ret) { emit({ ev: 'shares', purchaser: this.p.toString(), actual: us(ret, 21) }); },
});

// SafetyField emission 0x500830 (ecx = field; stdcall 5 args).
Interceptor.attach(at(0x500830), function () {
  const f = this.context.ecx, sp = this.context.esp;
  emit({
    ev: 'emit', field: f.toString(), kingdom: sp.add(4).readPointer().add(4).readU32(),
    pos: us(sp.add(8).readPointer(), 2), r: u(sp.add(0xc)), power: u(sp.add(0x10)),
    own: sp.add(0x14).readU8(), W: u(f.add(0x2c)), H: u(f.add(0x30)),
    cw: u(f.add(0x24)), ch: u(f.add(0x28)), nx: u(f.add(0x1c)), ny: u(f.add(0x20)),
  });
});

// Sensor refresh 0x52a750 (ecx = sensor); the lists after it.
Interceptor.attach(at(0x52a750), {
  onEnter() { this.s = this.context.ecx; },
  onLeave() {
    if (sensorLines >= SENSOR_CAP) return;
    sensorLines++;
    const s = this.s, lists = [];
    for (let k = 0; k < 4; k++) {
      const b = s.add(0x54 + k * 0x18).readPointer(), e = s.add(0x58 + k * 0x18).readPointer();
      lists.push(b.isNull() ? [] : ptrs(b, e));
    }
    emit({ ev: 'sensor', sensor: s.toString(), view: u(s.add(0xa8)), lists });
  },
});
