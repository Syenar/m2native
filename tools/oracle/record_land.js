// Dump the working heightmap (eLand +0x10, the grid the path network's
// terrain regions read) once the level runs, to compare with the port's
// field sample by sample (docs/gaps.md "Terrain regions"). Load before the
// mission starts (after background.js). Only reads memory.
//
// scene.dll [O, REA decompile]: eLand::UpdateHeightmap (export) runs
// Fill + Include on this+0x10 from this+0x14 (source); eHeightmap's grid is
// the first element of the vector at +0x40: [0] cell size, [1] half,
// [2] cell data (4 bytes a cell: i16 height in cm, u16 type bits),
// [4] width, [5] height (as Include indexes it); +0x24/+0x28 the offset.
// Writes <tmp>/m2oracle-<pid>-land-<label>.bin: "M2LD", u32 width, u32
// height, f32 cell, f32 offx, f32 offy, then the cells as stored; and a
// line per dump in <tmp>/m2oracle-<pid>-land.jsonl. Dumps at game 3 s and
// 10 s (labels 3s, 10s), the destination and the source maps.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const meta = new File(dir + '/m2oracle-' + Process.id + '-land.jsonl', 'w');
const scn = Process.getModuleByName('scene.dll');
let land = null, updates = 0;
Interceptor.attach(scn.getExportByName('?UpdateHeightmap@eLand@xLand@xScene@@QAEXABV?$eBoxGeneric@UVec2@@@xGeometry@@@Z'), {
  onEnter() { land = this.context.ecx; updates++; },
});
function dump(label, hm) {
  const g = hm.add(0x40).readPointer().readPointer();
  const cell = g.readFloat(), data = g.add(8).readPointer(), w = g.add(16).readU32(), h = g.add(20).readU32();
  const ox = hm.add(0x24).readFloat(), oy = hm.add(0x28).readFloat();
  const f = new File(dir + '/m2oracle-' + Process.id + '-land-' + label + '.bin', 'wb');
  const head = new ArrayBuffer(24);
  const v = new DataView(head);
  [0x4d, 0x32, 0x4c, 0x44].forEach((b, i) => v.setUint8(i, b));
  v.setUint32(4, w, true); v.setUint32(8, h, true); v.setFloat32(12, cell, true); v.setFloat32(16, ox, true); v.setFloat32(20, oy, true);
  f.write(head);
  f.write(data.readByteArray(w * h * 4));
  f.close();
  meta.write(JSON.stringify({ label, hm: hm.toString(), w, h, cell, off: [ox, oy], updates }) + '\n');
  meta.flush();
}
const getLand = new NativeFunction(scn.getExportByName('?Get@eLand@xLand@xScene@@SAAAV123@XZ'), 'pointer', []);
const done = {};
Interceptor.attach(scn.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), {
  onEnter() {
    const t = this.context.ecx.add(0x40).readU32();
    for (const [ms, label] of [[3000, '3s'], [10000, '10s']]) {
      if (t >= ms && !done[label]) {
        // No UpdateHeightmap seen since the script loaded: take the singleton (eLand::Get).
        if (!land) { try { land = getLand(); } catch (e) {} }
        if (!land) continue;
        done[label] = true;
        try { dump(label + '-dest', land.add(0x10).readPointer()); dump(label + '-src', land.add(0x14).readPointer()); } catch (e) { meta.write(JSON.stringify({ label, error: String(e) }) + '\n'); meta.flush(); }
      }
    }
  },
});
send({ record_land: true });
