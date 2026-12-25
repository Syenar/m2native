// Record where heroes' free potions come from (docs/gameplay.md §7.5.4:
// potions a new hero holds have effect 0 at +0x114). Load in
// GameStateLevel (after background.js). Only reads memory.
//
// Hooks (REA exe-decomp):
//   0x650bb0  HealthPotion default ctor behind the factory entry
//             TrivialConstructorObjectCreator<HealthPotion, Bottle> (+0x114 = 0)
//   0x650330  HealthPotion clone (vt+0x78 copies the source, effect included)
//   Both: the new item, its effect and a backtrace of Majesty2.exe return
//   addresses, so the caller can be named statically.
// Every 5 s: each living hero_* entity's inventory (extender index from the
// getter 0x415230, as 0x4e66a0 reads it; lists of stride 0x144 from +0x100,
// list count at +0xfc, item count at the list base, items after it),
// counted by item vtable (HealthPotion's from the first new potion seen,
// ManaPotion's likewise from 0x64f... not hooked: counted as "other").
//
// Writes <tmp>/m2oracle-<pid>-potions.jsonl:
//   {ev:"new", t, how:"ctor"|"clone", item, effect, bt}
//   {ev:"inv", t, e, name, hp:[...effects of HealthPotions], n}
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-potions.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const exe = Process.getModuleByName('Majesty2.exe');
const scn = Process.getModuleByName('scene.dll');
const A = (a) => exe.base.add(a - 0x400000);
let qc = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
const nameOf = (e) => { try { return e.isNull() ? null : stdString(e.add(0x84)); } catch (x) { return null; } };
const inExe = (p) => p.compare(exe.base) >= 0 && p.compare(exe.base.add(exe.size)) < 0;
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.FUZZY).filter(inExe).slice(0, 12).map((p) => p.toString()); } catch (e) { return []; } };
const eff = (it) => { try { return it.add(0x114).readFloat(); } catch (x) { return null; } };
let hpVt = null;
for (const [addr, how] of [[0x650bb0, 'ctor'], [0x650330, 'clone']]) {
  Interceptor.attach(A(addr), {
    onEnter() { this.b = bt(this.context); },
    onLeave(r) {
      if (r.isNull()) return;
      try { if (!hpVt) hpVt = r.readPointer(); } catch (x) {}
      const it = r;
      // The clone copies after the vtables are set; read the effect a quant later too.
      setTimeout(() => log({ ev: 'new', t: now(), how, item: it.toString(), effect: eff(it), bt: this.b }), 50);
    },
  });
}
const invIndex = new NativeFunction(A(0x415230), 'uint32', []);
const heroes = new Map();
for (const x of scn.enumerateExports().filter((x) => x.type === 'function' && x.name.indexOf('?DoSpawn@eSpawn@xEntity@@') >= 0)) {
  Interceptor.attach(x.address, { onLeave(r) { const n = nameOf(r); if (n && n.startsWith('hero_')) { heroes.set(r.toString(), n); log({ ev: 'hero', t: now(), e: r.toString(), name: n }); } } });
}
function inventory(e) {
  const ix = invIndex();
  const t = e.add(0xa0).readPointer();
  if (t.isNull()) return null;
  const a = t.add(0x14).readPointer(), b = t.add(0x18).readPointer();
  if (a.isNull() || ix >= b.sub(a).toInt32() / 4) return null;
  return a.add(ix * 4).readPointer();
}
setInterval(() => {
  for (const [k, n] of heroes) {
    const e = ptr(k);
    try {
      if (nameOf(e) !== n) { heroes.delete(k); continue; }
      const inv = inventory(e);
      if (!inv || inv.isNull()) continue;
      const lists = inv.add(0xfc).readU32();
      const hp = []; let other = 0;
      for (let i = 0; i < lists && i < 32; i++) {
        const base = inv.add(0x100 + i * 0x144);
        const c = base.readU32();
        for (let j = 0; j < c && j < 80; j++) {
          const it = base.add(4 + j * 4).readPointer();
          if (hpVt && it.readPointer().equals(hpVt)) hp.push(eff(it)); else other++;
        }
      }
      log({ ev: 'inv', t: now(), e: k, name: n, hp, n: other });
    } catch (x) { heroes.delete(k); }
  }
}, 5000);
