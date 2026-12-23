// Make the game write quick saves, the way F5 does (0x4ac480, reached
// from the in-game key handler 0x626b30 on DIK 0x3F). Load in
// GameStateLevel (after startmission.js and unpause.js). It saves once
// every SAVE_EVERY_FRAMES frames, SAVES times in all; each save is a
// `QuickSave-DDMMYY_hh-mm-ss` folder under the profile's
// saves/singles/Save<N>. Log: <tmp>/m2oracle-<pid>-quicksave.log.
//
// The saves land in the player's real profile (Documents/majesty2): copy
// them out afterwards and delete the Save<N> folders this made, and put
// back the profile's 0.profile (it records last_saves).
'use strict';
const SAVES = 3;
const SAVE_EVERY_FRAMES = 1500;
const quickSave = new NativeFunction(ptr(0x4ac480), 'uint8', [], 'mscdecl', { exceptions: 'propagate' });
const scn = Process.getModuleByName('scene.dll');
const log = [];
let mainTid = -1, frames = 0, done = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
// Runs from a replacement of GetMessageA, never from an attach callback.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (done < SAVES && this.threadId === mainTid && ++frames >= SAVE_EVERY_FRAMES) {
    frames = 0; done++;
    try { const r = quickSave(); log.push('quick save ' + done + ' -> ' + r + ' at ' + Date.now()); } catch (e) { log.push('quick save threw ' + e); }
  }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-quicksave.log', 'w');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
