// Record VisialStateManager people-inside switches: 0x535230 picks
// PEOPLE_INSIDE (count >= 1) or NO_PEOPLE_INSIDE for 0x535270 (a unit
// enters, from 0x56c2f0) and 0x5352d0 (a unit leaves, from 0x56ba80); REA
// decompile-all of Majesty2.exe. Logs the count (the stack argument), the
// entering/leaving caller and the game ms, as JSON lines in
// <tmp>/m2oracle-<pid>-vis.jsonl. Load before the map loads to see the
// start-up state, or any time after.
'use strict';
const DIR = Process.getTmpDir ? Process.getTmpDir() : '.';
const f = new File(DIR + '/m2oracle-' + Process.id + '-vis.jsonl', 'w');
const scn = Process.getModuleByName('scene.dll');
let quants = null;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { quants = this.context.ecx; } });
const ms = () => { try { return quants ? quants.add(0x40).readU32() : -1; } catch (e) { return -1; } };
let n = 0;
Interceptor.attach(ptr(0x535230), {
  onEnter() {
    if (n++ > 5000) return;
    const count = this.context.esp.add(4).readS32();
    const bt = Thread.backtrace(this.context, Backtracer.ACCURATE).slice(0, 4).map((p) => '0x' + p.toString(16));
    f.write(JSON.stringify({ t: ms(), count, inside: count >= 1, bt }) + '\n');
    f.flush();
  },
});
