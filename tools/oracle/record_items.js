// Record caravan income, perk items and elixir drinking (docs/gameplay.md
// §7.4.3, §7.5.7). Load once a mission is in GameStateLevel. Only reads
// memory.
//
// Writes <tmp>/m2oracle-<pid>-items.jsonl, one object per line; floats are
// raw u32 bits, rng the synced randomizer [state, counter]:
//   {ev:"caravan", now, c, cn, x, y, k, picks:[{tag, b, bn, x, y}], money}
//       CaravanBehaviour slot 21 0x4e8d70: the caravan (+0x54/+0x58), the
//       market (0x5723a0) / castle (0x5721c0) tests that passed in order,
//       and the GiveMoney 0x718280 amount
//   {ev:"elixir", now, item, owner, on, ty, perk, from, bt}  Elixir::Use 0x64e0e0
//       (+0x118 type, +0x114 perk, +0xe8 owner) with the caller and a fuzzy backtrace (bt)
//   {ev:"artefact", now, item, owner, on, name, perk, on1}  Activate 0x64d380
//   {ev:"enchant", now, item, owner, on, name, perk, ty}    Activate 0x4f95d0
//   {ev:"weapon_perks", now, w, perks, n0, n1}  0x4a2010: the weapon's perk
//       list (+0x184 count, +0x188 eNames) and the effect sets' total count
//       before and after
//   {ev:"perk", now, perk, ctx}  PerkExt::Add 0x66dfc0 inside one of the above
'use strict';
const MAX = 300000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-items.jsonl', 'a');
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const at = (a) => ptr(a);
const u32 = (p, o) => p.add(o || 0).readU32();
const hex = (p) => p.toString();
const tid = () => Process.getCurrentThreadId();
const now = () => at(0x87d090).readPointer().readU32();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
// An eName (refcount +0x28): its std::string at +0xc.
const ename = (p) => { try { return p.isNull() ? null : stdString(p.add(0xc)); } catch (x) { return null; } };
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.FUZZY).slice(0, 6).map(hex); } catch (e) { return []; } };
const owner = (item) => { try { return item.add(0xe8).readPointer(); } catch (x) { return ptr(0); } };

const cur = {};
Interceptor.attach(at(0x4e8d70), {
  onEnter() {
    const live = at(0xac4f10); // the caravans.set singleton (not read here)
    void live;
    this.rec = { ev: 'caravan', now: now(), picks: [], money: null };
    cur[tid()] = this.rec;
  },
  onLeave() { delete cur[tid()]; emit(this.rec); },
});
for (const [a, tag] of [[0x5723a0, 'market'], [0x5721c0, 'castle']]) {
  Interceptor.attach(at(a), {
    onEnter(args) { this.r = cur[tid()]; this.b = args[0]; },
    onLeave(ret) {
      if (!this.r || (ret.toUInt32() & 0xff) === 0) return;
      const b = this.b;
      this.r.picks.push({ tag, b: hex(b), bn: nameOf(b), x: u32(b, 0x54), y: u32(b, 0x58) });
    },
  });
}
// 0x429480(owner) is called with the caravan right before GiveMoney.
Interceptor.attach(at(0x429480), function (args) {
  const r = cur[tid()]; if (!r || r.c) return;
  const c = args[0];
  r.c = hex(c); r.cn = nameOf(c); r.x = u32(c, 0x54); r.y = u32(c, 0x58);
});
Interceptor.attach(at(0x718280), function () {
  const r = cur[tid()]; if (r) r.money = u32(this.context.esp, 4);
});

function item(ev, extra) {
  return {
    onEnter() {
      const it = this.context.ecx, o = owner(it);
      this.rec = Object.assign({ ev, now: now(), item: hex(it), owner: hex(o), on: nameOf(o), from: hex(this.returnAddress), bt: bt(this.context), perks: [] }, extra(it));
      cur[tid()] = this.rec;
    },
    onLeave() { delete cur[tid()]; emit(this.rec); },
  };
}
Interceptor.attach(at(0x64e0e0), item('elixir', (it) => ({ ty: u32(it, 0x118), perk: ename(it.add(0x114).readPointer()) })));
Interceptor.attach(at(0x64d380), item('artefact', (it) => ({ name: ename(it.add(0x114).readPointer()), perk: ename(it.add(0x118).readPointer()) })));
Interceptor.attach(at(0x4f95d0), item('enchant', (it) => ({ name: ename(it.add(0x114).readPointer()), perk: ename(it.add(0x118).readPointer()), ty: u32(it, 0x11c) })));
Interceptor.attach(at(0x66dfc0), function (args) {
  const r = cur[tid()];
  if (r && r.perks) r.perks.push(ename(args[0]));
});

const setsTotal = (p) => { try { const k = p.readU32(); let t = 0; for (let i = 0; i < k && i < 8; i++) t += p.add(4 + i * 0xc4).readU32(); return [k, t]; } catch (e) { return null; } };
Interceptor.attach(at(0x4a2010), {
  onEnter(args) {
    const w = args[0], sets = args[1];
    const k = u32(w, 0x184), perks = [];
    for (let i = 0; i < k && i < 5; i++) perks.push(ename(w.add(0x188 + 4 * i).readPointer()));
    this.rec = { ev: 'weapon_perks', now: now(), w: hex(w), wn: null, perks, n0: setsTotal(sets) };
    this.sets = sets;
  },
  onLeave() { this.rec.n1 = setsTotal(this.sets); if (this.rec.perks.length) emit(this.rec); },
});
send({ items: 'loaded' });
