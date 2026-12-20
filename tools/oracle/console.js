// Run Majesty 2 console commands on the game's main thread.
//
// Load after background.js. Queue commands with run("..."), or edit the
// list at the bottom. Each command runs at the start of the next scene
// clock step (eQuantControl::DeltaQuants). The clock function is replaced
// rather than hooked: code called from inside a Frida hook callback does
// not trigger other hooks, so a replacement is needed for the trace hooks
// below to see what the command does.
//
// Map loading: m2LoadLevel "<map folder under map/>" "<mission .mi name>",
// for example m2LoadLevel "single_missions/single_01" "single_01". The game
// joins the two as "map:mission" into an xScene::eLocation.
'use strict';
const log = [];
const scn = Process.getModuleByName('scene.dll');
const sc = Process.getModuleByName('script.dll');
const gb = Process.getModuleByName('gembase.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');

function readStd(s) {
  try {
    const cap = s.add(0x18).readU32();
    return (cap >= 16 ? s.add(4).readPointer() : s.add(4)).readCString();
  } catch (e) {
    return '?';
  }
}

const trace = [
  [sc.getExportByName('?LoadAtom@xScript@@YAPAVeAtom@1@ABVstring@@PAV3@@Z'), 'LoadAtom'],
  [sc.getExportByName('?SetErr@xScript@@YAXPAVeValue@xDda@@@Z'), 'script error'],
  [ptr(0x55c800), 'm2LoadLevel evaluate'],
  [ptr(0x452790), 'OnConsoleLoadLevel'],
  [scn.getExportByName('?Prepare@eManager@xScene@@QAEAAV12@UeLocation@2@@Z'), 'eManager::Prepare'],
];
for (const [addr, name] of trace) {
  try { Interceptor.attach(addr, { onEnter() { log.push(name); } }); } catch (e) { log.push('cannot hook ' + name); }
}
Interceptor.attach(scn.getExportByName('?Set@eLocation@xScene@@QAEXABVstring@@@Z'), {
  onEnter(a) { log.push('eLocation::Set ' + readStd(a[0])); },
});

const exec = new NativeFunction(gb.getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const dqAddr = scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z');
const deltaQuants = new NativeFunction(dqAddr, 'void', ['pointer', 'int'], 'thiscall');

const queue = [];
Interceptor.replace(dqAddr, new NativeCallback(function (self, ms) {
  if (queue.length) {
    const cmd = queue.shift();
    log.push('>>> ' + cmd);
    try {
      const s = Memory.alloc(64);
      strCtor(s, Memory.allocUtf8String(cmd));
      exec(s, ptr(0));
      log.push('done');
    } catch (e) {
      log.push('threw ' + e);
    }
  }
  deltaQuants(self, ms);
}, 'void', ['pointer', 'int'], 'thiscall'));

globalThis.run = (cmd) => queue.push(cmd);
rpc.exports = { run: (cmd) => { queue.push(cmd); } };
setInterval(() => { if (log.length) send({ console: log.splice(0, 60) }); }, 1000);

// Commands to run once the script loads:
run('m2LoadLevel "single_missions/single_01" "single_01"');
