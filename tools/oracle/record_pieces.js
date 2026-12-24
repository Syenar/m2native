// Building damage: logs each BuildingPieces damage call (0x5485c0: new
// health percent, the hit point, 0 = none, then the top breaks first) and
// every piece it breaks (0x53fdb0, ECX the BuildingPiece extender: its
// entity at +0x14, the entity's def name at +0x84 and position at +0x54).
// Log: <tmp>/m2oracle-<pid>-pieces.log. Used for docs/visual-compare.md
// round 4 (the castle at 40 %).
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const f = new File(dir + '/m2oracle-' + Process.id + '-pieces.log', 'a');
const out = (s) => { f.write(s + '\n'); f.flush(); };
const stdString = (s) => { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return '?'; } };
const ent = (ext) => { try { const e = ext.add(0x14).readPointer(); return stdString(e.add(0x84)) + ' id ' + e.add(0xa8).readU16() + ' at ' + [0x54, 0x58, 0x5c].map((o) => e.add(o).readFloat().toFixed(2)); } catch (x) { return '? ' + x; } };
Interceptor.attach(ptr(0x5485c0), {
  onEnter() {
    const sp = this.context.esp;
    const pct = sp.add(4).readFloat();
    const pt = sp.add(12).readPointer();
    out('damage ' + ent(this.context.ecx) + ' to ' + pct.toFixed(2) + ' last ' + this.context.ecx.add(0xc0).readFloat().toFixed(2) + ' point ' + [0, 4, 8].map((o) => pt.add(o).readFloat().toFixed(2)));
  },
});
Interceptor.attach(ptr(0x53fdb0), { onEnter() { out('  break ' + ent(this.context.ecx)); } });
out('record_pieces loaded');
