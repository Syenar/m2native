// Keep Majesty 2 running in the background: the game pauses and stops its
// videos when it isn't the active window, so report its main window as active.
// Load with Frida (REA load_frida_script). Set HWND to the GEM_MainWindow handle
// (`launcher.ps1 list <pid>`).
const HWND = ptr(globalThis.M2_HWND || 0);
const u = Process.getModuleByName('user32.dll');
for (const n of ['GetForegroundWindow', 'GetActiveWindow', 'GetFocus'])
  Interceptor.replace(u.getExportByName(n), new NativeCallback(() => HWND, 'pointer', [], 'stdcall'));
Interceptor.replace(u.getExportByName('IsIconic'), new NativeCallback(() => 0, 'int', ['pointer'], 'stdcall'));
send({ background: true });
