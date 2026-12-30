// Keep Majesty 2 out of the user's way while it runs for recordings.
// Load it right after starting the game (start.ps1), before the launcher
// choice is made:
//   * the launcher is answered with "Majesty 2" without a click;
//   * game windows are created hidden, off-screen, without a taskbar button,
//     and are never activated, so the game cannot take the foreground;
//   * the game still believes it is the active window (otherwise it pauses
//     and stops its videos);
//   * dialogs are reported with send() instead of being shown, and any
//     window that still reaches the screen is hidden or moved off it.
// (A separate hidden desktop would be cleaner, but Direct3D 9 cannot create
// a device there.)
const u = Process.getModuleByName('user32.dll');
const nf = (n, r, a) => new NativeFunction(u.getExportByName(n), r, a, 'stdcall');
const OFF = -32000;

// Launcher: the main thread sleeps at 0x40e605 until the launcher sets
// done (+0xc); +0x10 is the chosen game (0 = Majesty 2), +0xd is cancel.
// Another game: write its index to <tmp>/m2oracle-<pid>-game.txt before
// loading this script (the expansions' order in the launcher list is not
// checked).
let GAME = 0;
try {
  const g = parseInt(File.readAllText((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-game.txt').trim(), 10);
  if (g >= 0) GAME = g;
} catch (e) { }
Interceptor.attach(ptr(0x87c118).readPointer(), { onEnter() {
  if (!this.returnAddress.equals(ptr(0x40e609))) return;
  const s = this.context.esi;
  s.add(0x10).writeU32(GAME); s.add(0xd).writeU8(0); s.add(0xc).writeU8(1);
} });

const findW = nf('FindWindowW', 'pointer', ['pointer', 'pointer']);
const cls = Memory.allocUtf16String('GEM_MainWindow');
let hw = ptr(0);
const main = () => (hw.isNull() ? (hw = findW(cls, ptr(0))) : hw);
for (const n of ['GetForegroundWindow', 'GetActiveWindow', 'GetFocus'])
  Interceptor.replace(u.getExportByName(n), new NativeCallback(() => main(), 'pointer', [], 'stdcall'));
Interceptor.replace(u.getExportByName('IsIconic'), new NativeCallback(() => 0, 'int', ['pointer'], 'stdcall'));
for (const n of ['SetForegroundWindow', 'BringWindowToTop', 'SetActiveWindow', 'SetFocus'])
  Interceptor.replace(u.getExportByName(n), new NativeCallback(() => 1, 'int', ['pointer'], 'stdcall'));

// Top-level windows: hidden at creation, off-screen, tool-window style.
for (const n of ['CreateWindowExA', 'CreateWindowExW'])
  Interceptor.attach(u.getExportByName(n), { onEnter(a) {
    if (!a[8].isNull()) return; // child window
    a[0] = ptr((a[0].toUInt32() | 0x80 | 0x08000000) & ~0x40000); // TOOLWINDOW|NOACTIVATE, no APPWINDOW
    a[3] = ptr(a[3].toUInt32() & ~0x10000000);                     // not WS_VISIBLE
    a[4] = ptr(OFF); a[5] = ptr(OFF);
  } });
const showW = nf('ShowWindow', 'int', ['pointer', 'int']);
Interceptor.replace(u.getExportByName('ShowWindow'), new NativeCallback((h, c) => showW(h, c === 0 ? 0 : 4), 'int', ['pointer', 'int'], 'stdcall'));
const swp = nf('SetWindowPos', 'int', ['pointer', 'pointer', 'int', 'int', 'int', 'int', 'uint']);
Interceptor.replace(u.getExportByName('SetWindowPos'), new NativeCallback((h, a, x, y, cx, cy, f) => {
  f |= 0x10 | 0x4; // NOACTIVATE, NOZORDER
  if (!(f & 0x2)) { x = OFF; y = OFF; } // keep it off-screen
  return swp(h, a, x, y, cx, cy, f);
}, 'int', ['pointer', 'pointer', 'int', 'int', 'int', 'int', 'uint'], 'stdcall'));
const mw = nf('MoveWindow', 'int', ['pointer', 'int', 'int', 'int', 'int', 'int']);
Interceptor.replace(u.getExportByName('MoveWindow'), new NativeCallback((h, x, y, cx, cy, r) => mw(h, OFF, OFF, cx, cy, r), 'int', ['pointer', 'int', 'int', 'int', 'int', 'int'], 'stdcall'));

// Dialogs are reported instead of shown.
for (const n of ['MessageBoxA', 'MessageBoxW']) {
  const w = n.endsWith('W');
  Interceptor.replace(u.getExportByName(n), new NativeCallback((h, t) => { try { send({ dialog: w ? t.readUtf16String() : t.readCString() }); } catch (e) {} return 1; }, 'int', ['pointer', 'pointer', 'pointer', 'uint'], 'stdcall'));
}
for (const n of ['DialogBoxParamA', 'DialogBoxParamW', 'DialogBoxIndirectParamA', 'DialogBoxIndirectParamW'])
  Interceptor.replace(u.getExportByName(n), new NativeCallback(() => { send({ dialog: n }); return 1; }, 'int', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'stdcall'));

// Windows made without the hooked entry points (CreateDialog* builds its
// window inside user32, so the CreateWindowEx hooks never see it; GEM's
// "Exception" box is one) are caught here: a dialog is reported, hidden and
// closed with its own button; any other window of the game found on screen is moved
// back off-screen. Checked as soon as a dialog is created and every 250 ms.
const pidSelf = Process.id;
const k = (n, r, a) => nf(n, r, a);
const enumW = k('EnumWindows', 'int', ['pointer', 'pointer']);
const enumC = k('EnumChildWindows', 'int', ['pointer', 'pointer', 'pointer']);
const tidOf = k('GetWindowThreadProcessId', 'uint', ['pointer', 'pointer']);
const visible = k('IsWindowVisible', 'int', ['pointer']);
const rectOf = k('GetWindowRect', 'int', ['pointer', 'pointer']);
const clsOf = k('GetClassNameW', 'int', ['pointer', 'pointer', 'int']);
const textOf = k('InternalGetWindowText', 'int', ['pointer', 'pointer', 'int']); // sends no message to the busy game thread
const post = k('PostMessageW', 'int', ['pointer', 'uint', 'pointer', 'pointer']);
const buf = Memory.alloc(4096), rc = Memory.alloc(16), pidBuf = Memory.alloc(4);
const str = (f, h) => { f(h, buf, 2048); return buf.readUtf16String(); };
const reported = new Set();
const ctrlId = k('GetDlgCtrlID', 'int', ['pointer']);
function tame(h) {
  if (h.isNull()) return;
  const c = str(clsOf, h);
  if (c === '#32770') {
    // A dialog stays a target until it is gone, even once hidden, because
    // its modal loop blocks the game. It is closed with its own first
    // button (GEM's "Exception" box has a single OK button with id 2,
    // IDCANCEL), posted as a click.
    if (visible(h)) showW(h, 0);
    const parts = [str(textOf, h)];
    let button = null;
    enumC(h, new NativeCallback((ch) => {
      const t = str(textOf, ch); if (t) parts.push(t);
      if (button === null && str(clsOf, ch) === 'Button') button = ch;
      return 1;
    }, 'int', ['pointer', 'pointer'], 'stdcall'), ptr(0));
    const key = h.toString();
    if (!reported.has(key)) { reported.add(key); send({ dialog: parts.join(' | ') }); }
    if (button !== null) post(h, 0x111, ptr(ctrlId(button) & 0xffff), button); // WM_COMMAND, BN_CLICKED
    else post(h, 0x111, ptr(2), ptr(0)); // WM_COMMAND IDCANCEL
    return;
  }
  if (!visible(h)) return;
  rectOf(h, rc);
  const x = rc.readS32(), y = rc.add(4).readS32();
  if (x < -10000 && y < -10000) return; // already off-screen
  swp(h, ptr(0), OFF, OFF, 0, 0, 0x1 | 0x4 | 0x10); // NOSIZE|NOZORDER|NOACTIVATE
}
for (const n of ['CreateDialogParamA', 'CreateDialogParamW', 'CreateDialogIndirectParamA', 'CreateDialogIndirectParamW'])
  Interceptor.attach(u.getExportByName(n), { onLeave(r) { tame(r); } });
const sweep = new NativeCallback((h) => {
  tidOf(h, pidBuf);
  if (pidBuf.readU32() === pidSelf) tame(h);
  return 1;
}, 'int', ['pointer', 'pointer'], 'stdcall');
setInterval(() => { try { enumW(sweep, ptr(0)); } catch (e) {} }, 250);
// OutputDebugString works by raising 0x40010006 and catching it itself.
// Any game code that Frida calls (loadmap.js, events.js, exec.js...) and
// that logs a debug line would have that exception taken for a crash, so
// the debugger copy of the game's debug lines is dropped (they also go to
// M2_Debug.log).
for (const n of ['OutputDebugStringA', 'OutputDebugStringW']) {
  for (const mod of ['kernelbase.dll', 'kernel32.dll']) {
    try { Interceptor.replace(Process.getModuleByName(mod).getExportByName(n), new NativeCallback(() => {}, 'void', ['pointer'], 'stdcall')); } catch (e) {}
  }
}
// Hardware vertex processing. eScreenInfo::Create (render.dll +0x57b30)
// picks the device's behaviour flags per display mode from the caps
// (0x40/0x50 with hardware T&L), but when the desktop mode is not in the
// adapter's mode list it adds a fallback mode with 0x20, software vertex
// processing [O, REA decompile of render.dll]. On a 1280x720 virtual-display
// desktop the game made its device with flags 0x22 and spent ~2 ms in each
// of ~480 DrawIndexedPrimitive calls a frame: one frame a second [R, run
// 4684, probe_frame.js]. Ask for hardware vertex processing instead.
{
  const d9 = Process.findModuleByName('d3d9.dll') || Module.load('d3d9.dll');
  let cdHooked = false;
  Interceptor.attach(d9.getExportByName('Direct3DCreate9'), { onLeave(r) {
    if (r.isNull() || cdHooked) return;
    cdHooked = true;
    Interceptor.attach(r.readPointer().add(16 * 4).readPointer(), { onEnter(a) {
      const fl = a[4].toUInt32();
      if (fl & 0x20) a[4] = ptr(((fl & ~0x20) | 0x40) >>> 0);
    } });
  } });
}

// Losing activation pauses the game [O, REA app-decomp / kai-decomp]:
// app.dll's eWindow::WndProc (export, 0x10011d80) hands WM_ACTIVATE to
// eWindow::Proc (0x10011bf0), which takes active = LOWORD(wParam) != 0 and
// not minimized and on a change sends eEvent 0x12; MainGameWindow
// (0x625060) then pauses in single player and shows PANEL_PAUSE, or skips a
// cut-scene. The faked GetForegroundWindow/GetActiveWindow do not stop the
// message, so an inactive WM_ACTIVATE is rewritten to WA_ACTIVE at the
// WndProc's entry, and each rewrite is reported.
{
  const app = Process.getModuleByName('app.dll');
  let inactive = 0;
  Interceptor.attach(app.getExportByName('?WndProc@eWindow@xMsw@xApp@@KGJPAUHWND__@@IIJ@Z'), { onEnter(a) {
    if (a[1].toUInt32() !== 6) return; // WM_ACTIVATE
    const wp = a[2].toUInt32();
    if ((wp & 0xffff) !== 0) return;
    a[2] = ptr(1); // WA_ACTIVE, not minimized
    send({ activate: 'inactive WM_ACTIVATE rewritten to active', wparam: wp, count: ++inactive });
  } });
}

// Keyboard and mouse come only through DirectInput [O, REA app-decomp]:
// xHid::eDxBased (app.dll) sets cooperative level 6 (non-exclusive,
// foreground; CooperativeLevel 0x10010460, Init 0x10010530) and its
// Update (0x100105e0) reads up to 20 buffered events a frame and hands
// them to the device; eWindow::Proc takes no key messages. With
// GetForegroundWindow faked above, DirectInput may count the hidden game as
// the foreground window [I] and pass the real keyboard and mouse to it, so a
// key pressed in another program (Escape: event 0x6ddd3c → GameStateLevel
// 0x455980 → IngameMenuWindow 0x61eb70) would reach the game. The runs
// drive the game through its handlers only, so Update is replaced by one
// that reads nothing (thiscall, one bool argument, RET 4; the callers
// 0x10010a20 / 0x10010fc0 ignore its result).
{
  const app = Process.getModuleByName('app.dll');
  let told = false;
  Interceptor.replace(app.getExportByName('?Update@eDxBased@xHid@@QAE_N_N@Z'), new NativeCallback(function (self, flag) {
    if (!told) { told = true; send({ input: 'DirectInput keyboard/mouse reads dropped' }); }
    return 0;
  }, 'int', ['pointer', 'int'], 'thiscall'));
}

send({ background: true });
