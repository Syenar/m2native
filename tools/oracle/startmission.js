// Start a single mission through the game's own menu states, without
// clicks. Load after background.js once the main menu is up; load
// statewatch.js too to see the states change.
//
// The steps are what the menus do:
//   1. evSingleGame 0x6ad05e: MainMenu -> SingleGame/SelectMission.
//   2. 0x6ddd18 with an xScene::eLocation "map:mission" (what picking a
//      mission in the list sends; the state keeps it at +0x24).
//   3. 0x6ddd14 (StartSingleGameAction, the start button): the state
//      loads that location and moves on to the level. Sent without step 2
//      it dereferences an empty location and the game crashes.
// Each step runs on the main thread from the message loop, some frames
// after the previous one. Log: <tmp>/m2oracle-<pid>-start.log.
//
// The mission is single_01 unless <tmp>/m2oracle-<pid>-location.txt names
// another location `dir:mission` under map/, for example
// `single_missions/single_02:single_02` or a campaign level such as
// `campaign_01/12_trade_posts:12_tradepost`. A campaign level started this
// way runs as a single mission (its script, map and kingdoms; no campaign
// state such as carried lords or the briefing): the campaign menus go
// through GameStateBriefing (0x4587d0, its own eLocation at +0x24), which
// this script does not drive.
'use strict';
const tmp = Process.getTmpDir ? Process.getTmpDir() : '.';
let LOCATION = 'single_missions/single_01:single_01';
try {
  const t = File.readAllText(tmp + '/m2oracle-' + Process.id + '-location.txt').trim();
  if (t) LOCATION = t;
} catch (e) { }

const log = [];
const scn = Process.getModuleByName('scene.dll');
const base = Process.getModuleByName('base.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const locationCtor = new NativeFunction(scn.getExportByName('??0eLocation@xScene@@QAE@ABVstring@@@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const eventCtor = new NativeFunction(base.getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z'), 'pointer', ['pointer', 'uint32', 'pointer'], 'thiscall');
// 'propagate': the game throws and catches its own exceptions while it
// switches state; Frida's default would take the first one for a crash.
const eventSend = new NativeFunction(base.getExportByName('?Send@eEvent@@QAEXXZ'), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });

function sendEvent(id, data) {
  const ev = Memory.alloc(0x40);
  eventCtor(ev, id, data);
  eventSend(ev);
}
function location(text) {
  const s = Memory.alloc(0x20);
  strCtor(s, Memory.allocUtf8String(text));
  const loc = Memory.alloc(0x80); // eLocation is 0x54 bytes
  locationCtor(loc, s);
  return loc;
}
const keep = []; // event data must outlive the handlers
const steps = [
  [30, 'evSingleGame', () => sendEvent(0x6ad05e, Memory.alloc(16))],
  [30, 'pick ' + LOCATION, () => { const l = location(LOCATION); keep.push(l); sendEvent(0x6ddd18, l); }],
  [15, 'start', () => sendEvent(0x6ddd14, Memory.alloc(16))],
];

let mainTid = -1, frames = 0, step = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
// Run from a replacement of GetMessageA (not an attach callback), so an
// exception the game raises and handles never crosses Frida's hook frames.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (step < steps.length && this.threadId === mainTid && ++frames >= steps[step][0]) {
    const [, name, fn] = steps[step++];
    frames = 0;
    try { fn(); log.push('done: ' + name); } catch (e) { log.push(name + ' threw ' + e + ' at ' + (e.address || '?')); }
  }
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File(tmp + '/m2oracle-' + Process.id + '-start.log', 'w');
log.push('location ' + LOCATION);
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
