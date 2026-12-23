// Record hero mana and research once a map runs (docs/gameplay.md §6.19).
// Memory reads only; load in GameStateLevel.
//
// Lines of <tmp>/m2oracle-<pid>-mana.jsonl (floats as raw u32 bits):
//   {ev:"regen", o, n, v0, d, v1, min, max, flags}   ValueBounds add 0x442fe0
//       on a Game::Mana extender (vt 0x89af5c; bounds at ext +0x18:
//       value +0x1c, min +0x20, max +0x24, clamp flags +0x28/+0x29).
//   {ev:"mlevel", o, n, id, v0, max0, v1, max1}   Mana notify 0x569630 for
//       0x35 / 7 (level up, rpg change).
//   {ev:"mset", o, n, arg, v0, v1, max}       Mana set 0x5694d0 (spending
//       and potions; raises event 0x6ad121).
//   {ev:"mfirst", o, n, v, max}               first time an extender is seen
//   {ev:"inv", i, p0, dt, time, p1}           Inventor step 0x478300
//       (+4 the invention entry, time at entry +0x48; progress +0x10)
//   {ev:"lab", o, n, count0, count1, name, p} Laboratory quant 0x642b50
//       (queue count +0x38; front inventor before the step)
//   {ev:"invent", b, n, inv}                  InventUserAction apply 0x635000
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-mana.jsonl', 'w');
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o).readU32();
const hex = (p) => p.toString();
let buf = [], n = 0;
const MAX = 2000000;
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const now = () => at(0x87d090).readPointer().readU32();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const MANA_VT = 0x89af5c;
const seen = new Set();
function first(x) {
  const k = x.toString();
  if (seen.has(k)) return;
  seen.add(k);
  const o = x.add(0x14).readPointer();
  log({ ev: 'mfirst', t: now(), x: k, o: hex(o), n: nameOf(o), v: u32(x, 0x1c), max: u32(x, 0x24), min: u32(x, 0x20) });
}

Interceptor.attach(at(0x442fe0), {
  onEnter(a) {
    this.r = null;
    try {
      const b = this.context.ecx, x = b.sub(0x18);
      if (!x.readPointer().equals(at(MANA_VT))) return;
      first(x);
      const o = x.add(0x14).readPointer();
      this.b = b;
      this.r = { ev: 'regen', t: now(), x: hex(x), n: nameOf(o), v0: u32(b, 4), d: a[0].readU32(), min: u32(b, 8), max: u32(b, 0xc), flags: b.add(0x10).readU16() };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.v1 = u32(this.b, 4); log(this.r); } },
});
Interceptor.attach(at(0x569630), {
  onEnter(a) {
    this.r = null;
    try {
      const id = a[0].add(4).readU32() & 0x7fffffff;
      if (id !== 0x35 && id !== 7) return;
      const x = this.context.ecx;
      first(x);
      this.x = x;
      this.r = { ev: 'mlevel', t: now(), x: hex(x), n: nameOf(x.add(0x14).readPointer()), id, v0: u32(x, 0x1c), max0: u32(x, 0x24) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.v1 = u32(this.x, 0x1c); this.r.max1 = u32(this.x, 0x24); log(this.r); } },
});
Interceptor.attach(at(0x5694d0), {
  onEnter(a) {
    try {
      const x = this.context.ecx;
      first(x);
      this.x = x;
      this.r = { ev: 'mset', t: now(), x: hex(x), n: nameOf(x.add(0x14).readPointer()), arg: a[0].toUInt32(), v0: u32(x, 0x1c), min: u32(x, 0x20), max: u32(x, 0x24) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.v1 = u32(this.x, 0x1c); log(this.r); } },
});
Interceptor.attach(at(0x478300), {
  onEnter() {
    try {
      const i = this.context.ecx;
      this.i = i;
      const info = i.add(4).readPointer();
      this.r = { ev: 'inv', t: now(), i: hex(i), name: stdString(info.add(4)), p0: u32(i, 0x10), dt: delta.readU32(), time: u32(info, 0x48) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.p1 = u32(this.i, 0x10); log(this.r); } },
});
Interceptor.attach(at(0x642b50), {
  onEnter() {
    this.r = null;
    try {
      const l = this.context.ecx, c = u32(l, 0x38);
      if (!c) return;
      this.l = l;
      const node = l.add(0x34).readPointer().readPointer(), inv = node.add(8).readPointer();
      const o = l.add(0x14).readPointer();
      this.r = { ev: 'lab', t: now(), o: hex(o), n: nameOf(o), c0: c, name: stdString(inv.add(4).readPointer().add(4)), p: u32(inv, 0x10) };
    } catch (e) { this.r = null; }
  },
  onLeave() { if (this.r) { this.r.c1 = u32(this.l, 0x38); if (this.r.c1 !== this.r.c0) log(this.r); } },
});
Interceptor.attach(at(0x635000), { onEnter() { try { const a = this.context.ecx; log({ ev: 'invent', t: now(), inv: stdString(a.add(8)), money: u32(a, 0x44) }); } catch (e) {} } });
