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
// Known so far: Prepare's first step announces "loading started" (event
// 0x32f1); the game answers by showing its loading screen
// (LoadingScreenWindow vtable slot 0x30, 0x4097d0), and from the main menu
// that call does not return normally, so the load is abandoned and
// eManager's destructor reports "operation was not completed". Attempts run
// in order; the second skips the loading screen.
//
// Engine errors raised while a load runs are logged and swallowed, so the
// game stays usable for the next attempt. The log goes to
// <tmp>/m2oracle-<pid>-loadmap.log.
//
// Edit MAP and MISSION below, load after background.js.
'use strict';
const MAP = 'single_missions/single_01';
const MISSION = 'single_01';
const ATTEMPTS = [{ skipLoadingScreen: false }, { skipLoadingScreen: true }];

const log = [];
const exe = Process.getModuleByName('Majesty2.exe');
const scn = Process.getModuleByName('scene.dll');
const base = Process.getModuleByName('base.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const u = Process.getModuleByName('user32.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const eventCtor = new NativeFunction(base.getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z'), 'pointer', ['pointer', 'uint32', 'pointer'], 'thiscall');
const onConsoleLoadLevel = new NativeFunction(exe.base.add(0x52790), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const sym = (a) => { const m = Process.findModuleByAddress(a); return m ? m.name + '+' + a.sub(m.base).toString(16) : String(a); };
const bt = (ctx) => { try { return Thread.backtrace(ctx, Backtracer.ACCURATE).slice(0, 12).map(sym).join(' < '); } catch (e) { return '?'; } };

let loading = false, attempt = null, processed = false;

// eManager steps.
Interceptor.attach(scn.getExportByName('?Prepare@eManager@xScene@@QAEAAV12@UeLocation@2@@Z'), { onEnter() { if (loading) log.push('eManager::Prepare'); } });
Interceptor.attach(scn.getExportByName('?Process@eManager@xScene@@QAEXXZ'), {
  onEnter() { if (loading) { processed = true; log.push('eManager::Process'); } },
  onLeave() { if (loading) log.push('eManager::Process done'); },
});
// Stages and calls inside Prepare (scene.dll).
const trace = (addr, name) => Interceptor.attach(addr, {
  onEnter() { if (loading) log.push('> ' + name); },
  onLeave() { if (loading) log.push('< ' + name); },
});
trace(scn.base.add(0xbf070), 'scene full load');
trace(scn.base.add(0xbf470), 'scene partial load');
trace(scn.base.add(0xbfca0), 'progress begin (event 0x32f1)');
Interceptor.attach(scn.base.add(0xbfa60), { onEnter(a) { if (loading) { try { log.push('stage ' + a[0].readCString(80)); } catch (e) {} } } });
// What the loading screen's show method calls.
for (const off of [0x620cc0, 0x473ec0, 0x474250, 0x77a270, 0x4083e0, 0x4da9c0, 0x45f070, 0x40a030, 0x45f710, 0x40a210, 0x45f430, 0x409060])
  trace(ptr(off), 'ls ' + off.toString(16));

// The loading screen itself: traced, or skipped on attempts that say so.
const showLoadingScreen = ptr(0x4097d0);
const showOrig = new NativeFunction(showLoadingScreen, 'void', ['pointer'], 'thiscall');
Interceptor.replace(showLoadingScreen, new NativeCallback(function (self) {
  if (loading && attempt.skipLoadingScreen) { log.push('loading screen skipped'); return; }
  if (loading) log.push('> loading screen show');
  showOrig(self);
  if (loading) log.push('< loading screen show');
}, 'void', ['pointer'], 'thiscall'));

// Engine errors: while loading, log and return instead of showing the
// "editor [GEM] - Exception" box.
const errorFn = base.getExportByName('?Error@xDebug@@YAXPBDH0@Z');
const errorOrig = new NativeFunction(errorFn, 'void', ['pointer', 'int', 'pointer'], 'mscdecl');
Interceptor.replace(errorFn, new NativeCallback(function (file, line, msg) {
  let text = '?';
  try { text = msg.readCString() + ' (' + file.readCString() + ':' + line + ')'; } catch (e) {}
  if (!loading) { errorOrig(file, line, msg); return; }
  log.push('engine error: ' + text);
  log.push('  from ' + bt(this.context));
}, 'void', ['pointer', 'int', 'pointer'], 'mscdecl'));

// Every raised exception while loading (C++ throws are 0xE06D7363), with
// the C++ type name when there is one.
Interceptor.attach(Process.getModuleByName('kernelbase.dll').getExportByName('RaiseException'), { onEnter(a) {
  if (!loading) return;
  const code = a[0].toUInt32();
  if (code === 0x40010006 || code === 0x4001000a) return; // debug output
  let what = '';
  try {
    if (code === 0xe06d7363 && a[2].toUInt32() >= 3) {
      const info = a[3].add(8).readPointer();
      what = info.add(12).readPointer().add(4).readPointer().add(4).readPointer().add(8).readCString();
    }
  } catch (e) {}
  log.push('raise 0x' + code.toString(16) + ' ' + what + ' from ' + sym(this.returnAddress) + ' at ' + bt(this.context));
} });
// OutputDebugString is silenced by background.js: its 0x40010006 exception
// otherwise reads to Frida as a crash and abandons the load.
// ntdll's raise, which every software exception goes through.
Interceptor.attach(Process.getModuleByName('ntdll.dll').getExportByName('RtlRaiseException'), { onEnter(a) {
  if (!loading) return;
  try { log.push('RtlRaiseException 0x' + a[0].readU32().toString(16) + ' from ' + sym(this.returnAddress) + ' bt ' + bt(this.context)); } catch (e) { log.push('RtlRaiseException ?'); }
} });
Process.setExceptionHandler((d) => {
  if (loading) log.push('exception ' + d.type + ' at ' + sym(d.address) + ' memory ' + JSON.stringify(d.memory || null));
  return false;
});

function load() {
  loading = true; processed = false;
  try {
    const data = Memory.alloc(0x40);
    strCtor(data, Memory.allocUtf8String(MAP));
    strCtor(data.add(0x1c), Memory.allocUtf8String(MISSION));
    const ev = Memory.alloc(0x40);
    eventCtor(ev, 0x6ad08a, data);
    log.push('loading ' + MAP + ':' + MISSION + ' ' + JSON.stringify(attempt));
    onConsoleLoadLevel(ev);
    log.push('load returned');
  } catch (e) {
    log.push('threw ' + e + ' type=' + e.type + ' at ' + (e.address ? sym(e.address) : '?'));
    try {
      const c = e.context;
      log.push('  eip=' + sym(c.pc) + ' esp=' + c.sp + ' eax=' + c.eax + ' ecx=' + c.ecx + ' edx=' + c.edx);
      // For RaiseException the record is on the stack: code, flags, ..., args.
      const sp = c.sp;
      const words = []; for (let i = 0; i < 24; i++) words.push(sym(sp.add(i * 4).readPointer()));
      log.push('  stack ' + words.join(' '));
      log.push('  bt ' + bt(c));
    } catch (e2) { log.push('  (no context: ' + e2 + ')'); }
    try { if (e.memory) log.push('  memory ' + JSON.stringify(e.memory)); } catch (e3) {}
  }
  loading = false;
  log.push(processed ? 'RESULT map processed' : 'RESULT map not processed');
}

// Run each attempt from the main thread's message loop, outside any scene
// update (from inside DeltaQuants, eManager::Prepare fails), 30 frames
// apart, stopping once a load gets as far as Process.
let mainTid = -1; // the thread that runs the scene clock
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; } });
let next = 0, waitFrames = 0;
for (const [n, args] of [['GetMessageA', 4], ['GetMessageW', 4], ['PeekMessageA', 5], ['PeekMessageW', 5]]) {
  const types = ['pointer', 'pointer', 'uint', 'uint', 'uint'].slice(0, args);
  const orig = new NativeFunction(u.getExportByName(n), 'int', types, 'stdcall');
  Interceptor.replace(u.getExportByName(n), new NativeCallback(function (...a) {
    if (!loading && !processed && next < ATTEMPTS.length && this.threadId === mainTid && ++waitFrames > 30) {
      waitFrames = 0;
      attempt = ATTEMPTS[next++];
      load();
    }
    return orig(...a);
  }, 'int', types, 'stdcall'));
}

const LOG_FILE = (Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-loadmap.log';
let logFile = null;
try { logFile = new File(LOG_FILE, 'w'); } catch (e) {}
setInterval(() => {
  if (!log.length) return;
  const batch = log.splice(0, 500);
  if (logFile) { logFile.write(batch.join('\n') + '\n'); logFile.flush(); } else send({ loadmap: batch });
}, 1000);
