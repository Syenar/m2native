// Record building repairs, magic construction, fire thresholds and
// upgrades (docs/gameplay.md 6.5, 6.7 and 8.4 items 1, 2, 4 and 8). Load
// once a mission is in GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-repair.jsonl, one object per line; floats are
// raw u32 bits; a bounds value vb is [value, min, max, has_min, has_max]
// (Utility::ValueBounds<float> +4, +8, +0xc, +0x10, +0x11):
//   {ev:"consts", repair, magic}  m2Repair_Speed (0xac8f2c) and
//       m2MagicRepair_Speed (0xacb19c)
//   {ev:"add", rep, vb, lock, arg, dt, sets, v1}
//       Health Add 0x443070 (ecx = Health, bounds at +0x18, SetValue locks
//       +0x2d/+0x2e): rep = 1 when
//       called from RepairBuildingTask 0x51bb70, arg = the f32 added, dt =
//       eQuantImpl::delta, v1 = the value on return, sets = SetValue
//       0x56d260 calls (and nested Adds) during the Add: more than its own
//       store means a handler changed the value too (a hero's potion)
//   {ev:"magic", vb, lock, arg, dt, v1}
//       SetValue 0x56d260 from the building quant 0x549820 (magic
//       construction): vb of the Health (+0x18), lock = Health +0x2d/+0x2e,
//       arg = the f32 value set
//   {ev:"fire", last, pct, inb, lvl, starts:[...], stops:[...], rng0, rng1}
//       fire thresholds 0x547320(last, pct): inb = extender +0x74, lvl =
//       0x543a40's answer when it ran, starts = the prefixes 0x547100 was
//       called with, stops = the effect tag names 0x71bc50 was called on
//       directly (stopping or clearing), rng = synced generator
//   {ev:"upg", cur0, ann0, nslots, slot_h, vb0, vb1, cur1, ann1}
//       GotoNextUpgrade 0x53bcf0 (ecx = Upgrades: level +0x208, announced
//       +0x204, slots +0x20 count, slot health +0x24 + i*0x60 + 0x24); the
//       Health bounds around its SetMax 0x56d5b0 call
'use strict';
const MAX = 200000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-repair.jsonl', 'w');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const u = (p) => p.readU32();
const tid = () => Process.getCurrentThreadId();
const inRange = (a, lo, hi) => { const x = a.toUInt32(); return x >= lo && x <= hi; };
const vb = (p) => [u(p.add(4)), u(p.add(8)), u(p.add(0xc)), p.add(0x10).readU8(), p.add(0x11).readU8()];
const delta = Process.getModuleByName('gembase.dll').getExportByName('?delta@eQuantImpl@@1MA');
const rng = () => { const r = ptr(0x87d0d0).readPointer().readPointer(); return [u(r), u(r.add(4))]; };
const stdString = (s) => (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
emit({ ev: 'consts', repair: u(ptr(0xac8f2c)), magic: u(ptr(0xacb19c)) });

const adding = {};
Interceptor.attach(ptr(0x443070), {
  onEnter() {
    const h = this.context.ecx;
    this.h = h;
    this.rec = { ev: 'add', rep: inRange(this.returnAddress, 0x51bb70, 0x51be1b) ? 1 : 0, vb: vb(h.add(0x18)), lock: [h.add(0x2d).readU8(), h.add(0x2e).readU8()], arg: u(this.context.esp.add(4)), dt: u(delta), sets: 0 };
    this.outer = adding[tid()]; adding[tid()] = this.rec;
  },
  onLeave() {
    adding[tid()] = this.outer;
    if (this.outer) this.outer.sets += 1 + this.rec.sets;
    this.rec.v1 = u(this.h.add(0x1c)); emit(this.rec);
  },
});
Interceptor.attach(ptr(0x56d260), {
  onEnter() {
    // Count SetValue calls made while an Add runs (its own store is one;
    // more means an event handler changed health too, e.g. a potion).
    if (adding[tid()]) adding[tid()].sets++;
    if (!inRange(this.returnAddress, 0x549820, 0x549f78)) return;
    const h = this.context.ecx;
    this.h = h;
    this.rec = { ev: 'magic', vb: vb(h.add(0x18)), lock: [h.add(0x2d).readU8(), h.add(0x2e).readU8()], arg: u(this.context.esp.add(4)), dt: u(delta) };
  },
  onLeave() { if (this.rec) { this.rec.v1 = u(this.h.add(0x1c)); emit(this.rec); } },
});

const fire = {};
Interceptor.attach(ptr(0x547320), {
  onEnter() {
    const sp = this.context.esp;
    this.rec = { ev: 'fire', last: u(sp.add(4)), pct: u(sp.add(8)), inb: this.context.ecx.add(0x74).readU8(), starts: [], stops: [], rng0: rng() };
    fire[tid()] = this.rec;
  },
  onLeave() { delete fire[tid()]; this.rec.rng1 = rng(); emit(this.rec); },
});
// Calls made while 0x547320 runs on this thread. Return addresses are not
// used (Frida misreports them when several scripts hook the same entry):
// the first 0x543a40 gives lvl; 0x547100 calls are the starts; 0x71bc50
// calls outside a 0x547100 are the stops.
Interceptor.attach(ptr(0x543a40), {
  onEnter() { const r = fire[tid()]; this.r = r && r.lvl === undefined && !r.inStart ? r : null; },
  onLeave(ret) { if (this.r) this.r.lvl = ret.toInt32(); },
});
Interceptor.attach(ptr(0x547100), {
  onEnter() {
    const r = fire[tid()]; if (!r || r.inStart) return;
    r.starts.push(this.context.esp.add(4).readPointer().readCString());
    r.inStart = true; this.r = r;
  },
  onLeave() { if (this.r) delete this.r.inStart; },
});
Interceptor.attach(ptr(0x71bc50), function () {
  const r = fire[tid()];
  if (!r || r.inStart) return;
  let name = null;
  try { name = stdString(this.context.esp.add(8).readPointer().readPointer().add(0xc)); } catch (e) {}
  r.stops.push(name);
});

const upg = {};
Interceptor.attach(ptr(0x53bcf0), {
  onEnter() {
    const g = this.context.ecx;
    this.g = g;
    const cur = g.add(0x208).readS32(), ns = g.add(0x20).readS32();
    this.rec = { ev: 'upg', cur0: cur, ann0: g.add(0x204).readU8(), nslots: ns, slot_h: cur >= 0 && cur < ns ? u(g.add(0x24 + cur * 0x60 + 0x24)) : null };
    upg[tid()] = this.rec;
  },
  onLeave() {
    delete upg[tid()];
    const r = this.rec;
    r.cur1 = this.g.add(0x208).readS32(); r.ann1 = this.g.add(0x204).readU8();
    if (r.hp) { r.vb1 = vb(r.hp.add(0x18)); delete r.hp; }
    emit(r);
  },
});
Interceptor.attach(ptr(0x56d5b0), function () {
  const r = upg[tid()]; if (!r || r.hp) return;
  r.hp = this.context.ecx; r.vb0 = vb(r.hp.add(0x18)); r.setmax = u(this.context.esp.add(4));
});
send({ record_repair: true });
