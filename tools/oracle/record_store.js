// Record the micropayment store as the game sees it (docs/gaps.md
// "Commodity version and mission filters"): the item table and every state
// the store returns. Only reads memory and attaches entry/exit hooks.
//
// The table (Application 0x4010d0 + 100, 0x483f10; filled by the
// SellingItemsXMLLoader 0x482bc0 from the store's "GlobalStore"
// GameItemsFile, then the defaults 0x484c60) is blocks of 0x804 bytes, one
// per type 0..5: a count at +4, entries of 0x40 bytes from +8: +0 kind,
// +0x10 the product key (16 bytes, the store's map key), +0x20 the name
// (MSVC 8 std::string), +0x3c type [O, 0x484c60 / 0x608670 / 0x4df8a0].
// The state of an entry is 0x7f56a0(key) on the store 0x483ef0(0)
// (Application +0x74): 0xfffe not in the store, 0x1013 owned, 0x50 needs
// an activation code, 0x9b7a code activated (0x7f6770 / 0x7f9040), 8 when
// the store is off [O].
//
// Only item names and states leave the process: the product keys are
// used in memory to tie a state to its table entry and are never written,
// and nothing of the store's records or codes is read. Lines of
// <tmp>/m2oracle-<pid>-store.jsonl (the recording folder):
//   {ev:"table", type, i, kind, name, t3c}   once per entry, at load
//   {ev:"state", name, ret}                  0x7f56a0 (first per entry and
//                                            result; entries not in the
//                                            table are not logged)
//   {ev:"filter", name, type, ret}           0x484ae0
// and micropayment.txt (`NAME STATE` per table entry whose state was seen,
// the file m2 reads, world/build.rs) in m2's own config folder
// (%APPDATA%/m2native, created when missing), else in the recording folder.
// Nothing is written to the game folder or the profile.
'use strict';
const DIR = Process.getTmpDir();
const out = new File(DIR + '/m2oracle-' + Process.id + '-store.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
function sstr(p) {
  try {
    const n = p.add(0x14).readU32(), cap = p.add(0x18).readU32();
    if (n > cap || n > 4000 || cap < 15) return null;
    return (cap >= 16 ? p.add(4).readPointer() : p.add(4)).readUtf8String(n);
  } catch (e) { return null; }
}
const hex = (p, n) => { try { return Array.from(new Uint8Array(p.readByteArray(n))).map((b) => (b < 16 ? '0' : '') + b.toString(16)).join(''); } catch (e) { return null; } };
const names = {}, states = {};
// m2's config folder (m2-launch Config::default_path on Windows):
// %APPDATA%/m2native, else <home>/AppData/Roaming/m2native. Created with
// CreateDirectoryW when missing (an existing folder is fine).
function envVar(name) {
  try {
    const get = new NativeFunction(Process.getModuleByName('kernel32.dll').getExportByName('GetEnvironmentVariableW'), 'uint32', ['pointer', 'pointer', 'uint32']);
    const buf = Memory.alloc(2 * 1024);
    const n = get(Memory.allocUtf16String(name), buf, 1024);
    return n > 0 && n < 1024 ? buf.readUtf16String(n) : null;
  } catch (e) { return null; }
}
const HOME = Process.getHomeDir ? Process.getHomeDir() : null;
const APPDATA = envVar('APPDATA') || (HOME ? HOME + '/AppData/Roaming' : null);
const CONF_DIR = APPDATA ? APPDATA.replace(/\\/g, '/') + '/m2native' : null;
const CONF = CONF_DIR ? CONF_DIR + '/micropayment.txt' : null;
function ensureConfDir() {
  try {
    const mk = new NativeFunction(Process.getModuleByName('kernel32.dll').getExportByName('CreateDirectoryW'), 'int', ['pointer', 'pointer']);
    mk(Memory.allocUtf16String(CONF_DIR.replace(/\//g, '\\')), ptr(0));
  } catch (e) { /* the write below falls back to <tmp> */ }
}
let confOk = null;
function writeFile() {
  const lines = Object.keys(states).filter((k) => names[k]).map((k) => names[k] + ' 0x' + (states[k] >>> 0).toString(16));
  const text = '# micropayment states of this install (record_store.js)\n' + lines.join('\n') + '\n';
  if (CONF && confOk !== false) {
    if (confOk === null) ensureConfDir();
    try { const f = new File(CONF, 'w'); f.write(text); f.close(); confOk = true; return; } catch (e) { confOk = false; }
  }
  const f = new File(DIR + '/m2oracle-' + Process.id + '-micropayment.txt', 'w');
  f.write(text);
  f.close();
}
let dumped = false;
function dump(table) {
  if (dumped || table.isNull()) return;
  for (let t = 0; t < 6; t++) {
    const blk = table.add(t * 0x804);
    const n = blk.add(4).readU32();
    if (n > 32) continue;
    for (let i = 0; i < n; i++) {
      const e = blk.add(8 + i * 0x40);
      const key = hex(e.add(0x10), 16), name = sstr(e.add(0x20));
      if (key && name) names[key] = name;
      log({ ev: 'table', type: t, i, kind: e.readS32(), name, t3c: e.add(0x3c).readS32() });
    }
  }
  dumped = true;
}
// 0x483f10 returns the table; dump it the first time anything asks.
Interceptor.attach(ptr(0x483f10), { onLeave(r) { try { dump(r); } catch (e) { log({ ev: 'err', m: '' + e }); } } });
Interceptor.attach(ptr(0x7f56a0), {
  onEnter(a) { this.key = hex(a[0], 16); },
  onLeave(r) {
    const v = r.toInt32();
    if (this.key && states[this.key] !== v) {
      states[this.key] = v;
      if (names[this.key]) { log({ ev: 'state', name: names[this.key], ret: v }); writeFile(); }
    }
  },
});
Interceptor.attach(ptr(0x484ae0), {
  onEnter(a) { this.name = sstr(a[0]); this.type = a[1].toInt32(); },
  onLeave(r) { if (this.name) log({ ev: 'filter', name: this.name, type: this.type, ret: r.toInt32() & 0xff }); },
});
send({ store: true });
