// End every pause on the scene clock (eQuantControl pause set at +0x34)
// and, with KEEP_RUNNING, refuse new ones: the main menu pauses the scene
// again after a map is loaded from it by loadmap.js, which would freeze the
// map being recorded.
const KEEP_RUNNING = true;
const sc = Process.getModuleByName('scene.dll');
const dq = sc.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z');
const endP = new NativeFunction(sc.getExportByName('?EndPause@eQuantControl@xScene@@QAEXUeId@12@@Z'), 'void', ['pointer', 'uint32'], 'thiscall', { exceptions: 'propagate' });
const refused = new Map();
if (KEEP_RUNNING) {
  Interceptor.replace(sc.getExportByName('?BeginPause@eQuantControl@xScene@@QAEXUeId@12@@Z'), new NativeCallback(function (self, id) {
    refused.set(id, (refused.get(id) || 0) + 1);
  }, 'void', ['pointer', 'uint32'], 'thiscall'));
}
let done = false;
Interceptor.attach(dq, { onEnter() {
  if (done) return; done = true;
  const qc = this.context.ecx, ids = [];
  (function walk(n, d) { if (d > 20 || n.add(0x11).readU8()) return; walk(n.readPointer(), d + 1); ids.push(n.add(0xc).readU32()); walk(n.add(8).readPointer(), d + 1); })(qc.add(0x38).readPointer().add(4).readPointer(), 0);
  for (const id of ids) endP(qc, id);
  send({ unpaused: ids });
} });
setInterval(() => { if (refused.size) { send({ refusedPauses: Array.from(refused, ([k, v]) => [k.toString(16), v]) }); refused.clear(); } }, 10000);
