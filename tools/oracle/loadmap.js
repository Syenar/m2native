// Load a map in the running game without the menus.
//
// Majesty 2's console command m2LoadLevel only reaches the level loader
// (OnConsoleLoadLevel, 0x452790) from in-game states; at the main menu the
// event goes to the mission-preview handler instead. This script calls
// 0x452790 itself, on the main thread, with the same event the console
// sends (0x6ad08a, data = two std::strings: map folder under map/ and the
// mission name). The game joins them as "map:mission" into an
// xScene::eLocation, then runs eManager::Prepare and Process.
//
// Edit MAP and MISSION below, load after background.js.
'use strict';
const MAP = 'single_missions/single_01';
const MISSION = 'single_01';

const log = [];
const scn = Process.getModuleByName('scene.dll');
const base = Process.getModuleByName('base.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const eventCtor = new NativeFunction(base.getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z'), 'pointer', ['pointer', 'uint32', 'pointer'], 'thiscall');
const onConsoleLoadLevel = new NativeFunction(ptr(0x452790), 'void', ['pointer'], 'mscdecl');

Interceptor.attach(scn.getExportByName('?Prepare@eManager@xScene@@QAEAAV12@UeLocation@2@@Z'), { onEnter() { log.push('eManager::Prepare'); } });
Interceptor.attach(scn.getExportByName('?Process@eManager@xScene@@QAEXXZ'), { onEnter() { log.push('eManager::Process'); }, onLeave() { log.push('eManager::Process done'); } });

// Errors the engine raises (xDebug::Error) and C++ throws.
Interceptor.attach(base.getExportByName('?Error@xDebug@@YAXPBDH0@Z'), { onEnter(a) {
  try { log.push('engine error: ' + a[2].readCString() + ' (' + a[0].readCString() + ':' + a[1].toInt32() + ')'); } catch (e) {}
} });
try {
  Interceptor.attach(Process.getModuleByName('MSVCR80.dll').getExportByName('_CxxThrowException'), { onEnter() {
    log.push('C++ throw from ' + DebugSymbol.fromAddress(this.returnAddress));
  } });
} catch (e) {}

// Run the load from the main thread's message loop, outside any scene
// update (from inside DeltaQuants, eManager::Prepare fails).
let pending = true, waitFrames = 0;
function load() {
  try {
    const data = Memory.alloc(0x40);
    strCtor(data, Memory.allocUtf8String(MAP));
    strCtor(data.add(0x1c), Memory.allocUtf8String(MISSION));
    const ev = Memory.alloc(0x40);
    eventCtor(ev, 0x6ad08a, data);
    log.push('loading ' + MAP + ':' + MISSION);
    onConsoleLoadLevel(ev);
    log.push('load returned');
  } catch (e) {
    log.push('threw ' + e);
  }
}
const u = Process.getModuleByName('user32.dll');
let mainTid = -1; // the thread that runs the scene clock
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
for (const n of ['PeekMessageA', 'PeekMessageW']) {
  const orig = new NativeFunction(u.getExportByName(n), 'int', ['pointer', 'pointer', 'uint', 'uint', 'uint'], 'stdcall');
  Interceptor.replace(u.getExportByName(n), new NativeCallback(function (m, h, a, b, r) {
    if (pending && this.threadId === mainTid && ++waitFrames > 30) { pending = false; load(); }
    return orig(m, h, a, b, r);
  }, 'int', ['pointer', 'pointer', 'uint', 'uint', 'uint'], 'stdcall'));
}
setInterval(() => { if (log.length) send({ loadmap: log.splice(0, 60) }); }, 1000);
