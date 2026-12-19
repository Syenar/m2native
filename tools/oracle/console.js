// Run one console command on the game's main thread, e.g.
//   m2LoadLevel "single_missions/single_01"
// The command is executed from the next frame's eQuantControl::DeltaQuants call.
const CMD = globalThis.M2_CMD || 'm2LoadLevel "single_missions/single_01"';
const g = Process.getModuleByName('gembase.dll');
const exec = new NativeFunction(g.getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl');
const ctor = new NativeFunction(Process.getModuleByName('MSVCP80.dll').getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const dq = Process.getModuleByName('scene.dll').getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z');
let done = false;
Interceptor.attach(dq, { onEnter() {
  if (done) return; done = true;
  const s = Memory.alloc(64); ctor(s, Memory.allocUtf8String(CMD)); exec(s, ptr(0));
  send({ exec: CMD });
} });
