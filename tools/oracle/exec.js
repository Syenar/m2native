// Run console commands in the game from the main thread's message loop,
// one every few frames. Output the game prints goes to its own
// M2_Debug.log (Documents/majesty2); console writer output is logged. Load after loadmap.js (it silences
// OutputDebugString, which native calls from Frida cannot survive).
'use strict';
// The commands: <tmp>/m2oracle-<pid>-commands.txt (one per line) when it
// exists, else the default below. A line `wait N` delays the next one by N
// frames.
let COMMANDS = ['m2SpawnCrowd "beast_rat" "bad_rough" 12'];
try {
  const t = File.readAllText((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-commands.txt');
  const c = t.split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length);
  if (c.length) COMMANDS = c;
} catch (e) {}
const gb = Process.getModuleByName('gembase.dll');
const scn = Process.getModuleByName('scene.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const exec = new NativeFunction(gb.getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl', { exceptions: 'propagate' });
const log = [];
// Console output (xConsole::eWriter::Add) while a command runs.
let running = false, out = '';
Interceptor.attach(Process.getModuleByName('base.dll').getExportByName('?Add@eWriter@xConsole@@IAEXPBD@Z'), { onEnter(a) { if (running) { try { out += a[0].readCString(); } catch (e) {} } } });
let mainTid = -1, frames = 0, i = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
// Runs from a replacement of GetMessageA, not an attach callback: the game
// raises and handles exceptions inside these calls, and one crossing
// Frida's attach frames crashes the game.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (i >= COMMANDS.length || this.threadId !== mainTid || ++frames < 5) return gmOrig(msg, hwnd, lo, hi);
  const cmd = COMMANDS[i++]; frames = 0;
  // `wait N` holds the next command back N more frames.
  const w = /^wait\s+(\d+)$/.exec(cmd);
  if (w) { frames = 5 - parseInt(w[1], 10); log.push('waiting ' + w[1]); return gmOrig(msg, hwnd, lo, hi); }
  running = true; out = '';
  try { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(cmd)); exec(s, ptr(0)); log.push('ran ' + cmd + (out ? ': ' + out : '')); } catch (e) { log.push(cmd + ' threw ' + e); }
  running = false;
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-exec.log', 'w');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
