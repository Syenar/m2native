// Find where a frame's time goes in the hidden game. Load right after
// background.js (before the D3D device is made). Only reads, except that it
// calls IDirect3D9::GetAdapterCount / GetAdapterIdentifier once when the
// device is created.
//
// Writes <tmp>/m2oracle-<pid>-frame.log (text):
//   d3d create sdk, adapters: n, identifier of each (description, driver)
//   CreateDevice adapter, type (1 HAL, 2 REF, 3 SW), behaviour flags, focus
//     window, back buffer w x h, windowed, swap effect, interval, result
//   every 5 s: frames, Present calls and the ms spent inside them,
//     TestCooperativeLevel calls and their results, NextQuant calls and the
//     ms inside them, Sleep calls/ms on the main thread, game time;
//     render.dll eScreen::GetReady (+0x57520) calls and false results,
//     RecoverLostDevice (+0x57200) calls, ms and true results, and
//     RenderAcquireDevice (+0x57340) calls and ms [O, REA decompile of
//     render.dll: GetReady runs RecoverLostDevice whenever
//     TestCooperativeLevel fails, and that runs a full SetMode when
//     GetForegroundWindow is the device window]
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const f = new File(dir + '/m2oracle-' + Process.id + '-frame.log', 'a');
const log = (s) => { f.write(new Date().toISOString() + ' ' + s + '\n'); f.flush(); };
const k32 = Process.getModuleByName('kernel32.dll');
const qpc = new NativeFunction(k32.getExportByName('QueryPerformanceCounter'), 'int', ['pointer'], 'stdcall');
const qpf = new NativeFunction(k32.getExportByName('QueryPerformanceFrequency'), 'int', ['pointer'], 'stdcall');
const qb = Memory.alloc(8); qpf(qb); const freq = qb.readU64().toNumber() / 1000;
const ms = () => { qpc(qb); return qb.readU64().toNumber() / freq; };
const st = { ready: 0, notReady: 0, recover: 0, recoverMs: 0, recoverOk: 0, acquire: 0, acquireMs: 0, present: 0, presentMs: 0, tcl: 0, tclRes: {}, quant: 0, quantMs: 0, sleep: 0, sleepMs: 0, peek: 0 };
let mainTid = 0, qc = null;
const vt = (o, i) => o.readPointer().add(i * 4).readPointer();
const hooked = new Set();
function hookDevice(dev) {
  const pr = vt(dev, 17), tc = vt(dev, 3);
  if (!hooked.has(pr.toString())) {
    hooked.add(pr.toString());
    Interceptor.attach(pr, { onEnter() { this.t = ms(); }, onLeave() { st.present++; st.presentMs += ms() - this.t; } });
  }
  if (!hooked.has(tc.toString())) {
    hooked.add(tc.toString());
    Interceptor.attach(tc, { onLeave(r) { st.tcl++; const k = '0x' + (r.toUInt32() >>> 0).toString(16); st.tclRes[k] = (st.tclRes[k] || 0) + 1; } });
  }
}
function hookD3D(d3d) {
  try {
    const n = new NativeFunction(vt(d3d, 4), 'uint', ['pointer'], 'stdcall')(d3d);
    log('adapters: ' + n);
    const id = Memory.alloc(1200);
    const gi = new NativeFunction(vt(d3d, 5), 'int', ['pointer', 'uint', 'uint', 'pointer'], 'stdcall');
    for (let a = 0; a < n; a++) { if (gi(d3d, a, 0, id) === 0) log('adapter ' + a + ': ' + id.add(512).readCString() + ' | ' + id.readCString() + ' | ' + id.add(1024).readCString()); }
  } catch (e) { log('adapter query failed ' + e); }
  const cd = vt(d3d, 16);
  if (hooked.has(cd.toString())) return; hooked.add(cd.toString());
  Interceptor.attach(cd, {
    onEnter(a) {
      this.pp = a[5]; this.out = a[6];
      const pp = a[5];
      log('CreateDevice adapter ' + a[1].toUInt32() + ' type ' + a[2].toUInt32() + ' flags 0x' + a[4].toUInt32().toString(16) + ' focus ' + a[3] +
        ' bb ' + pp.readU32() + 'x' + pp.add(4).readU32() + ' fmt ' + pp.add(8).readU32() + ' count ' + pp.add(12).readU32() + ' swap ' + pp.add(24).readU32() +
        ' hwnd ' + pp.add(28).readPointer() + ' windowed ' + pp.add(32).readU32() + ' refresh ' + pp.add(48).readU32() + ' interval 0x' + pp.add(52).readU32().toString(16));
    },
    onLeave(r) { log('CreateDevice -> 0x' + (r.toUInt32() >>> 0).toString(16)); if (r.toUInt32() === 0) hookDevice(this.out.readPointer()); },
  });
}
const d9 = Process.findModuleByName('d3d9.dll') || Module.load('d3d9.dll');
Interceptor.attach(d9.getExportByName('Direct3DCreate9'), { onEnter(a) { this.sdk = a[0].toUInt32(); }, onLeave(r) { log('Direct3DCreate9 sdk ' + this.sdk + ' -> ' + r); if (!r.isNull()) hookD3D(r); } });
const scn = Process.findModuleByName('scene.dll');
function hookScene(m) {
  Interceptor.attach(m.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; mainTid = Process.getCurrentThreadId(); this.t = ms(); }, onLeave() { st.quant++; st.quantMs += ms() - this.t; } });
}
if (scn) hookScene(scn); else { const iv = setInterval(() => { const m = Process.findModuleByName('scene.dll'); if (m) { clearInterval(iv); hookScene(m); } }, 200); }
Interceptor.attach(k32.getExportByName('Sleep'), { onEnter(a) { if (Process.getCurrentThreadId() === mainTid) { this.t = ms(); this.on = 1; st.sleep++; } }, onLeave() { if (this.on) st.sleepMs += ms() - this.t; } });

function hookRender(m) {
  const b = m.base;
  Interceptor.attach(b.add(0x57520), { onLeave(r) { st.ready++; if ((r.toUInt32() & 0xff) === 0) st.notReady++; } });
  Interceptor.attach(b.add(0x57200), { onEnter() { this.t = ms(); }, onLeave(r) { st.recover++; st.recoverMs += ms() - this.t; if (r.toUInt32() & 0xff) st.recoverOk++; } });
  Interceptor.attach(b.add(0x57340), { onEnter() { this.t = ms(); }, onLeave() { st.acquire++; st.acquireMs += ms() - this.t; } });
  log('render.dll at ' + b);
}
{ const m = Process.findModuleByName('render.dll'); if (m) hookRender(m); else { const iv = setInterval(() => { const r = Process.findModuleByName('render.dll'); if (r) { clearInterval(iv); hookRender(r); } }, 100); } }
let last = ms();
setInterval(() => {
  const now = ms(), wall = now - last; last = now;
  let gt = -1; try { if (qc) gt = qc.add(0x40).readU32(); } catch (e) {}
  log('wall ' + wall.toFixed(0) + ' present ' + st.present + ' (' + st.presentMs.toFixed(0) + ' ms) tcl ' + st.tcl + ' ' + JSON.stringify(st.tclRes) +
    ' ready ' + st.ready + '/' + st.notReady + ' notready recover ' + st.recover + ' (' + st.recoverMs.toFixed(0) + ' ms, ' + st.recoverOk + ' ok) acquire ' + st.acquire + ' (' + st.acquireMs.toFixed(0) + ' ms) quant ' + st.quant + ' (' + st.quantMs.toFixed(0) + ' ms) sleep ' + st.sleep + ' (' + st.sleepMs.toFixed(0) + ' ms) game ' + gt);
  for (const k of ['ready', 'notReady', 'recover', 'recoverMs', 'recoverOk', 'acquire', 'acquireMs', 'present', 'presentMs', 'tcl', 'quant', 'quantMs', 'sleep', 'sleepMs']) st[k] = 0; st.tclRes = {};
}, 5000);
log('probe_frame loaded');
