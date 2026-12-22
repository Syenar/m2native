// Send game events from the main thread's message loop, one every few
// frames. Load after loadmap.js (it silences OutputDebugString, which
// native calls from Frida cannot survive).
//
// EVENTS: [event id, frames to wait before it]. 0x331e is evGameModeSet,
// which the level state sends when a map starts; the AI only runs while
// game mode is set.
'use strict';
const EVENTS = [[0x6ddd14, 10]];
const base = Process.getModuleByName('base.dll');
const scn = Process.getModuleByName('scene.dll');
const eventCtor = new NativeFunction(base.getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z'), 'pointer', ['pointer', 'uint32', 'pointer'], 'thiscall');
const eventSend = new NativeFunction(base.getExportByName('?Send@eEvent@@QAEXXZ'), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
const log = [];
let mainTid = -1, frames = 0, i = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
// Runs from a replacement of GetMessageA, not an attach callback: the game
// raises and handles exceptions inside these calls, and one crossing
// Frida's attach frames crashes the game.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (i >= EVENTS.length || this.threadId !== mainTid || ++frames < EVENTS[i][1]) return gmOrig(msg, hwnd, lo, hi);
  const [id] = EVENTS[i++]; frames = 0;
  try { const ev = Memory.alloc(0x40); eventCtor(ev, id, Memory.alloc(16)); eventSend(ev); log.push('sent ' + id.toString(16)); } catch (e) { log.push('send ' + id.toString(16) + ' threw ' + e); }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-events.log', 'w');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
