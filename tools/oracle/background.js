// Keep Majesty 2 out of the user's way while it runs for recordings.
// Load it right after starting the game (start.ps1), before the launcher
// choice is made:
//   * the launcher is answered with "Majesty 2" without a click;
//   * game windows are created hidden, off-screen, without a taskbar button,
//     and are never activated, so the game cannot take the foreground;
//   * the game still believes it is the active window (otherwise it pauses
//     and stops its videos);
//   * dialogs are reported with send() instead of being shown.
// (A separate hidden desktop would be cleaner, but Direct3D 9 cannot create
// a device there.)
const u = Process.getModuleByName('user32.dll');
const nf = (n, r, a) => new NativeFunction(u.getExportByName(n), r, a, 'stdcall');
const OFF = -32000;

// Launcher: the main thread sleeps at 0x40e605 until the launcher sets
// done (+0xc); +0x10 is the chosen game (0 = Majesty 2), +0xd is cancel.
Interceptor.attach(ptr(0x87c118).readPointer(), { onEnter() {
  if (!this.returnAddress.equals(ptr(0x40e609))) return;
  const s = this.context.esi;
  s.add(0x10).writeU32(0); s.add(0xd).writeU8(0); s.add(0xc).writeU8(1);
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
send({ background: true });
