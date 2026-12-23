// Point the game's "My Documents" at another folder, so its profiles,
// saves, options and logs go there and the player's own
// Documents\majesty2 is never read or written. Load FIRST, before
// background.js (the launcher is still waiting then).
//
// io.dll xIo::MyDocumentsPath (0x1000a260, REA decompile-all of io.dll)
// asks SHGetFolderPathA(CSIDL_PERSONAL | CREATE) once and keeps the path in
// a 260-byte buffer at io.dll+0x2a128, with io.dll+0x2a118 pointing at it
// once filled; ProfilePath (0x1000a300) and the resource names starting
// with '@' build on it. This script writes the sandbox path into that
// buffer (and the pointer), and also answers SHGetFolderPathA for
// CSIDL_PERSONAL with it in case the game asks again.
//
// The sandbox folder: <tmp>/m2oracle-<pid>-docs.txt names it, else
// <tmp>/m2sandbox. It must contain majesty2\profiles (copy a profile in).
'use strict';
const tmp = Process.getTmpDir ? Process.getTmpDir() : '.';
let DOCS = tmp + '\\m2sandbox';
try {
  const t = File.readAllText(tmp + '/m2oracle-' + Process.id + '-docs.txt').trim();
  if (t) DOCS = t;
} catch (e) {}
const io = Process.getModuleByName('io.dll');
const buf = io.base.add(0x2a128), cached = io.base.add(0x2a118);
const before = buf.readCString();
buf.writeAnsiString(DOCS);
cached.writePointer(buf);
const sh = Process.getModuleByName('shell32.dll').getExportByName('SHGetFolderPathA');
Interceptor.attach(sh, {
  onEnter(a) { this.csidl = a[1].toInt32() & 0xff; this.out = a[4]; },
  onLeave(r) { if (this.csidl === 5) { this.out.writeAnsiString(DOCS); r.replace(ptr(0)); } },
});
const f = new File(tmp + '/m2oracle-' + Process.id + '-sandbox.log', 'w');
f.write('documents ' + JSON.stringify(before) + ' -> ' + DOCS + '\n');
f.flush();
