// Record every sound the game starts: audio.dll's
// xAudio::xSound::eManager::Alloc (0x1000caf0) with the resource name, the
// flags (1 play, 4 ambient/2-D, 2 loop), the position and the first
// Majesty2.exe return addresses on the stack (0x67a8xx = the desc player,
// 0x67d8xx = the ask queue; the next frames name the raiser, e.g. 0x4e21f0
// for hits). Also logs Ask (0x680390) attempts with their event tag.
// Lines of <tmp>/m2oracle-<pid>-sound.jsonl:
//   {ev:"alloc", now, name, flags, pos:[x,y,z], h, exe:[ret...]}
//   {ev:"ask", now, tag}
// Load in GameStateLevel (after unpause.js). Reads memory only.
'use strict';
const MAX = 200000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-sound.jsonl', 'w');
const now = () => { try { return ptr(0x87d090).readPointer().readU32(); } catch (e) { return -1; } };
const exe = Process.getModuleByName('Majesty2.exe');
const au = Process.getModuleByName('audio.dll');
let n = 0;
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
// eName<eResourceNameTag>: try the string at +0, then a pointer to one.
function nameOf(p) {
  const a = stdString(p);
  if (a && /^[\x20-\x7e]+$/.test(a)) return a;
  try { const b = stdString(p.readPointer()); if (b) return b; } catch (e) {}
  try { return p.readPointer().readCString(); } catch (e) { return null; }
}
const alloc = au.getExportByName('?Alloc@eManager@xSound@xAudio@@QAE?ATeHandle@23@ABV?$eName@W4eResourceNameTag@xIo@@@xIo@@KABUVec3@@@Z');
Interceptor.attach(alloc, {
  onEnter(a) {
    // thiscall with a hidden return slot: a[0] = &handle, a[1] = name, a[2] = flags, a[3] = &pos
    this.ret = a[0];
    this.rec = { ev: 'alloc', now: now(), name: nameOf(a[1]), flags: a[2].toUInt32() };
    try { const p = a[3]; this.rec.pos = [p.readFloat(), p.add(4).readFloat(), p.add(8).readFloat()]; } catch (e) {}
    const bt = Thread.backtrace(this.context, Backtracer.FUZZY).filter((r) => r.compare(exe.base) >= 0 && r.compare(exe.base.add(exe.size)) < 0);
    this.rec.exe = bt.slice(0, 4).map((r) => r.toString());
  },
  onLeave() {
    if (n++ >= MAX) return;
    try { this.rec.h = this.ret.readU32(); } catch (e) {}
    out.write(JSON.stringify(this.rec) + '\n');
    out.flush();
  },
});
// Ask 0x680390 (thiscall on the ask manager): the event tag is a cached tag
// pointer whose text sits at its +0 std::string [I]; logged raw too.
Interceptor.attach(ptr(0x680390), {
  onEnter(a) {
    if (n++ >= MAX) return;
    const rec = { ev: 'ask', now: now(), args: [a[0], a[1], a[2]].map((x) => x.toString()) };
    out.write(JSON.stringify(rec) + '\n');
    out.flush();
  },
});
send({ sound_recorder: dir + '/m2oracle-' + Process.id + '-sound.jsonl' });
