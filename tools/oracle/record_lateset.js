// Settle two load-draw questions of gaps row 105 on single_03 (docs/missions.md
// §8.2): which zones the game puts into the path networks after they are
// built (the "late" set, each one a BSP rebuild with draws), and where the
// first ticks of the Periodic timers come from (5 of 6 are known).
//
// Static addresses, all from REA (scene.dll decompile-all, Majesty2.exe
// decompile-all, round E); no runtime scanning, no byte patching.
//   scene 0x100fb190  xPather::xNetwork ctor (calls Build)
//   scene 0x100faee0  xNetwork Build (gathers the zones already in storage)
//   scene 0x10096db0  xEntity::eZones::OnPnetInside (this: eZones; +0x14 the
//                     entity; +0x24/+0x28 its zone vector; +0xdf bit 0 = in)
//   scene 0x100fab60  xPather::xNetwork::InsertObstacle (cdecl: bounding
//                     object, entity, id), into every network
//   scene 0x100faa90  the queued-rebuild apply at the first query
//   exe   0x48f760    Periodic tick (thiscall; [ecx] == 0 = first tick,
//                     which calls 0x48f6d0 with a draw)
//   exe   0x48f6d0    Periodic restart (thiscall: float period, char rnd;
//                     rnd != 0 draws once)
// Entity def name: the entity's raw id string at +0x84 (record_pieces.js).
//
// Load right after attaching, before startmission.js. Only reads memory.
// Lines of <tmp>/m2oracle-<pid>-lateset.jsonl (c = synced counter, t = game
// ms or -1 before the clock exists):
//   {ev:"net", t, c, net}                       network ctor entered
//   {ev:"build", t, c, net, end}                Build entered / left (end)
//   {ev:"inside", t, c, ent, name, on, zones, ret}  OnPnetInside
//   {ev:"insert", t, c, ent, name, ret, r}      InsertObstacle (r = result)
//   {ev:"apply", t, c, net, end}                queued rebuilds applied
//   {ev:"p1", t, c, obj, ret, bt}               a Periodic's first tick
//                                               (bt: up to 6 fuzzy frames)
//   {ev:"prnd", t, c, obj, ret}                 0x48f6d0 with rnd set, from
//                                               anywhere other than 0x48f760
// Stops writing after LIMIT lines of each kind so a long run stays small.
'use strict';
const LIMIT = 3000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-lateset.jsonl', 'w');
const counts = {};
function write(o) {
  counts[o.ev] = (counts[o.ev] || 0) + 1;
  if (counts[o.ev] > LIMIT) return;
  out.write(JSON.stringify(o) + '\n');
}
setInterval(() => out.flush(), 1000);
const nowPtr = ptr(0x87d090);
const now = () => { try { const q = nowPtr.readPointer(); return q.isNull() ? -1 : q.readU32(); } catch (e) { return -1; } };
const gem = Process.getModuleByName('gembase.dll');
const RP = gem.findExportByName('?randomizer@xRnd@@3PAVeRandomizer@1@A') || ptr(0x87d0d0).readPointer();
const synced = RP.add(0x550);
const count = () => synced.add(4).readU32();
const scn = Process.getModuleByName('scene.dll');
const s = (va) => scn.base.add(va - 0x10000000);
const exe = Process.getModuleByName('Majesty2.exe');
const x = (va) => exe.base.add(va - 0x400000);
const where = (p) => { const m = Process.findModuleByAddress(p); return m ? m.name + ':' + p.sub(m.base).toString(16) : p.toString(); };
const stdString = (p) => { try { return (p.add(0x18).readU32() >= 16 ? p.add(4).readPointer() : p.add(4)).readCString(); } catch (e) { return null; } };
const entName = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
write({ ev: 'start', frida: Frida.version, c: count() });
out.flush();

Interceptor.attach(s(0x100fb190), {
  onEnter() { write({ ev: 'net', t: now(), c: count(), net: this.context.ecx.toString() }); },
});
Interceptor.attach(s(0x100faee0), {
  onEnter() { this.net = this.context.ecx.toString(); write({ ev: 'build', t: now(), c: count(), net: this.net }); },
  onLeave() { write({ ev: 'build', t: now(), c: count(), net: this.net, end: 1 }); },
});
Interceptor.attach(s(0x10096db0), {
  onEnter() {
    const z = this.context.ecx;
    try {
      const ent = z.add(0x14).readPointer();
      const n = z.add(0x28).readPointer().sub(z.add(0x24).readPointer()).toUInt32() / 4;
      write({ ev: 'inside', t: now(), c: count(), ent: ent.toString(), name: entName(ent), on: z.add(0xdf).readU8() & 1, zones: n, ret: where(this.returnAddress) });
    } catch (e) { write({ ev: 'err', where: 'inside', e: String(e) }); }
  },
});
Interceptor.attach(s(0x100fab60), {
  onEnter(a) {
    this.ent = a[1];
    this.c = count();
    this.ret = where(this.returnAddress);
  },
  onLeave(r) {
    write({ ev: 'insert', t: now(), c: this.c, c1: count(), ent: this.ent.toString(), name: entName(this.ent), ret: this.ret, r: r.toInt32() });
  },
});
Interceptor.attach(s(0x100faa90), {
  onEnter() { this.net = this.context.ecx.toString(); this.c = count(); },
  onLeave() { const c = count(); if (c !== this.c) write({ ev: 'apply', t: now(), c: this.c, c1: c, net: this.net }); },
});
Interceptor.attach(x(0x48f760), {
  onEnter() {
    const obj = this.context.ecx;
    let first = false;
    try { first = obj.readU32() === 0; } catch (e) { return; }
    if (!first) return;
    let bt = [];
    try { bt = Thread.backtrace(this.context, Backtracer.FUZZY).slice(0, 6).map(where); } catch (e) { /* none */ }
    write({ ev: 'p1', t: now(), c: count(), obj: obj.toString(), ret: where(this.returnAddress), bt });
  },
});
const viaTick = x(0x48f760);
const tickEnd = x(0x48f7c4);
Interceptor.attach(x(0x48f6d0), {
  onEnter(a) {
    if ((a[1].toUInt32() & 0xff) === 0) return;
    const r = this.returnAddress;
    if (r.compare(viaTick) >= 0 && r.compare(tickEnd) <= 0) return;
    write({ ev: 'prnd', t: now(), c: count(), obj: this.context.ecx.toString(), ret: where(r) });
  },
});
