// Run console commands in the game from the main thread's message loop,
// one every few frames. Output the game prints goes to its own
// M2_Debug.log (Documents/majesty2); console writer output is logged. Load after loadmap.js (it silences
// OutputDebugString, which native calls from Frida cannot survive).
'use strict';
const COMMANDS = ['m2LoadLevel "single_missions/single_01" "single_01"'];
const gb = Process.getModuleByName('gembase.dll');
const scn = Process.getModuleByName('scene.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const exec = new NativeFunction(gb.getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl');
const log = [];
// Console output (xConsole::eWriter::Add) while a command runs.
let running = false, out = '';
Interceptor.attach(Process.getModuleByName('base.dll').getExportByName('?Add@eWriter@xConsole@@IAEXPBD@Z'), { onEnter(a) { if (running) { try { out += a[0].readCString(); } catch (e) {} } } });
let mainTid = -1, frames = 0, i = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
Interceptor.attach(Process.getModuleByName('user32.dll').getExportByName('GetMessageA'), { onEnter() {
  if (i >= COMMANDS.length || this.threadId !== mainTid || ++frames < 5) return;
  const cmd = COMMANDS[i++]; frames = 0;
  running = true; out = '';
  try { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(cmd)); exec(s, ptr(0)); log.push('ran ' + cmd + (out ? ': ' + out : '')); } catch (e) { log.push(cmd + ' threw ' + e); }
  running = false;
} });
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-exec.log', 'w');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
