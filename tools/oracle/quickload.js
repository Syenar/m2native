// Load the newest quick save of the profile the way F9 does
// (Majesty2.exe 0x4abfb0: the last save of the profile's list with
// savemethod 1, then 0x4abde0 -> 0x4abc20 (ValidatePayContent 0x4e0920)
// -> 0x4e0db0, the load of map.sav, mission.sav and state.sav). Use with
// sandbox.js so the profile is a copy. Load in GameStateLevel (after
// startmission.js and unpause.js). Then, SAVE_AFTER frames later, it
// quick saves (0x4ac480) once, so the game's own save of the loaded world
// can be read back. Log: <tmp>/m2oracle-<pid>-quickload.log.
'use strict';
let WAIT = 200, SAVE_AFTER = 1500, MODE = 'loadsave';
// <tmp>/m2oracle-<pid>-quickload.txt: `MODE [WAIT [SAVE_AFTER]]`, MODE one
// of load, save, loadsave.
try {
  const t = File.readAllText((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-quickload.txt').trim().split(/\s+/);
  if (t[0]) MODE = t[0];
  if (t[1]) WAIT = +t[1];
  if (t[2]) SAVE_AFTER = +t[2];
} catch (e) { }
const quickLoad = new NativeFunction(ptr(0x4abfb0), 'uint8', [], 'mscdecl', { exceptions: 'propagate' });
const quickSave = new NativeFunction(ptr(0x4ac480), 'uint8', [], 'mscdecl', { exceptions: 'propagate' });
const scn = Process.getModuleByName('scene.dll');
const tmp = Process.getTmpDir ? Process.getTmpDir() : '.';
const log = [];
let mainTid = -1, frames = 0, step = 0, quant = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter(a) { mainTid = this.threadId; quant += a[0].toInt32(); } });
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (this.threadId === mainTid) {
    frames++;
    if (step === 0 && frames >= WAIT) {
      step = 1; frames = 0;
      if (MODE !== 'save') {
        try { log.push('quick load -> ' + quickLoad() + ' at ' + Date.now()); } catch (e) { log.push('quick load threw ' + e); }
      }
    } else if (step === 1 && MODE !== 'load' && frames >= SAVE_AFTER) {
      step = 2;
      try { log.push('quick save -> ' + quickSave() + ' at ' + Date.now()); } catch (e) { log.push('quick save threw ' + e); }
    }
  }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File(tmp + '/m2oracle-' + Process.id + '-quickload.log', 'w');
setInterval(() => { log.push('frames ' + frames + ' step ' + step); f.write(log.splice(0).join('\n') + '\n'); f.flush(); }, 5000);
