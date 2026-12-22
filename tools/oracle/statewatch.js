// Log the game state machine's active state whenever it changes
// (GameStateManager::GetActiveStateName 0x7ee9d0 on the app's manager at
// app+0x20; app from 0x4010d0), polled on the main thread every 8 frames.
// Log: <tmp>/m2oracle-<pid>-state.log.
'use strict';
const scn = Process.getModuleByName('scene.dll');
const getApp = new NativeFunction(ptr(0x4010d0), 'pointer', [], 'mscdecl');
const activeName = new NativeFunction(ptr(0x7ee9d0), 'pointer', ['pointer', 'pointer'], 'thiscall');
const readStd = (s) => (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
const log = [];
let mainTid = -1, frames = 0, last = null;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
Interceptor.attach(Process.getModuleByName('user32.dll').getExportByName('GetMessageA'), { onEnter() {
  if (this.threadId !== mainTid || ++frames % 8) return;
  try {
    const out = Memory.alloc(0x20);
    const s = activeName(getApp().add(0x20).readPointer(), out);
    const name = readStd(s);
    if (name !== last) { log.push(new Date().toISOString() + ' ' + name); last = name; }
  } catch (e) { if (last !== 'error') { log.push('error ' + e); last = 'error'; } }
} });
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-state.log', 'w');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
