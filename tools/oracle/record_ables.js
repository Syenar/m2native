// Volume ability words (eVolume +4, xFlexibleFlags<eVolume>) from load to
// the first hits, to find what gives boss_ogre's selection boxes
// VA_CONTACT while its def's selection_box6.inc says {contact 0}
// (av2q/av2r2: their +4 is 148 at every hit) [R]. scene.dll [O REA]:
// eVolume::Load 0x10092350 sets bits only from {able ...} (FUN_10093950),
// eVolumes::Load 0x100949c0 matches def volumes by tag or VolumeAdds them,
// GetInstance 0x100921e0 copies the definition volume's +4, a fresh volume
// starts from the registered default DAT_101b0d30 (FUN_10093a70).
// Entry/exit hooks only, reads memory only. Writes
// <tmp>/m2oracle-<pid>-ables.jsonl:
//   {ev:"va", contact, overlap, select, def}  the bit numbers (exports) and
//       DAT_101b0d30, at load and again at the first logged hit
//   {ev:"vload", t, v, name, before, after}  eVolume::Load (thiscall)
//   {ev:"vsload", t, vs, ent}  eVolumes::Load entry (vs +0x10 the entity)
//   {ev:"inst", t, src, name, f_src, v, f}  GetInstance exit
//   {ev:"add", t, ent, v, name, f}  VolumeAdd exit
//   {ev:"hitv", t, v, ent, name, f}  eVolume::Collide entry, each volume
//       the first time it is seen (both sides)
// Volume names: +0xc the volume def, def +0x10 the tag, tag +0xc string.
// Only selection_box* volumes are logged for vload/inst/add (the ogre's),
// plus every volume at its first hit (at most 4000).
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-ables.jsonl', 'w');
let buf = [];
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const log = (o) => buf.push(JSON.stringify(o));
const scn = Process.getModuleByName('scene.dll');
const s = (va) => scn.base.add(va - 0x10000000);
let quants = null;
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { quants = this.context.ecx; } });
const now = () => { try { return quants ? quants.add(0x40).readU32() : -1; } catch (e) { return -1; } };
const readStd = (p) => (p.add(0x18).readU32() >= 16 ? p.add(4).readPointer() : p.add(4)).readCString();
// eVolume::Name 0x100552c0 returns the tag [[v+0xc]+0x10]; the tag points at its
// interned-name map node, whose std::string key starts at +0xc [R av2t-25596].
const printable = (t) => typeof t === 'string' && t.length > 0 && t.length < 64 && /^[\x20-\x7e]+$/.test(t);
const vname = (v) => {
  try { const t = readStd(v.add(0xc).readPointer().add(0x10).readPointer().readPointer().add(0xc)); return printable(t) ? t : null; } catch (e) { return null; }
};
const flags = (v) => { try { return v.add(4).readU32(); } catch (e) { return null; } };
const bit = (n) => { try { return scn.getExportByName('?' + n + '@xEntity@@3UeId2@?$eFlexibleFlags@VeVolume@xEntity@@V?$eSolidStorage@KH@xFlexibleFlags@@@xFlexibleFlags@@B').readS32(); } catch (e) { return null; } };
const va = () => log({ ev: 'va', t: now(), contact: bit('VA_CONTACT'), overlap: bit('VA_OVERLAP'), select: bit('VA_SELECT'), def: s(0x101b0d30).readU32() });
va();
const sel = (n, ...fs) => (n !== null && n.toLowerCase().startsWith('selection_box')) || fs.some((f) => f === 132 || f === 148);

Interceptor.attach(s(0x10092350), {
  onEnter() { this.v = this.context.ecx; this.n = vname(this.v); this.b = flags(this.v); },
  onLeave() { if (sel(this.n, this.b, flags(this.v))) log({ ev: 'vload', t: now(), v: this.v.toString(), name: this.n, before: this.b, after: flags(this.v) }); },
});
Interceptor.attach(s(0x100949c0), {
  onEnter() { try { log({ ev: 'vsload', t: now(), vs: this.context.ecx.toString(), ent: this.context.ecx.add(0x10).readPointer().toString() }); } catch (e) {} },
});
Interceptor.attach(s(0x100921e0), {
  onEnter() { this.src = this.context.ecx; },
  onLeave(rv) { const n = vname(this.src); if (sel(n, flags(this.src), flags(rv))) log({ ev: 'inst', t: now(), src: this.src.toString(), name: n, f_src: flags(this.src), v: rv.toString(), f: flags(rv) }); },
});
Interceptor.attach(scn.getExportByName('?VolumeAdd@xEntity@@YAPAVeVolume@1@PAVeEntity@1@ABVeTag@@@Z'), {
  onEnter(a) { this.e = a[0]; },
  onLeave(rv) { const n = vname(rv); if (sel(n, flags(rv))) log({ ev: 'add', t: now(), ent: this.e.toString(), v: rv.toString(), name: n, f: flags(rv) }); },
});
const seen = new Set();
let nhit = 0, vaAgain = false;
Interceptor.attach(s(0x10091b20), {
  onEnter(a) {
    if (nhit >= 4000) return;
    for (const v of [a[0], a[1]]) {
      const f = flags(v), k = v.toString() + ':' + f;
      if (seen.has(k)) continue;   // re-logged whenever the volume's ables change
      seen.add(k); nhit++;
      let ent = null; try { ent = v.add(0x18).readPointer().toString(); } catch (e) {}
      log({ ev: 'hitv', t: now(), v: v.toString(), ent, name: vname(v), f });
      if (!vaAgain) { vaAgain = true; va(); }
    }
  },
});
