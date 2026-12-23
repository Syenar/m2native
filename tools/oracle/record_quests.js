// Record mission quest state changes with the game time (docs/missions.md
// section 9). Load once a mission is in GameStateLevel (with unpause.js).
// Only reads memory.
//
// Quest::Quant 0x669310 (ecx = the quest): +8 launched (set by Launch
// 0x668ab0), +0xc result (1 won, 2 lost), +0x1c the name (std::string).
// The game time is eQuantControl +0x40 (ms, what record_tick.js reads),
// taken from the last NextQuant.
//
// Writes <tmp>/m2oracle-<pid>-quests.jsonl:
//   {ev:"quest", t, name, launched, result}   a quest's state changed
//   {ev:"tick", t}                            every 10 s (real time)
//   {ev:"order", t, kind}                     a script order: waypoint
//       (0x4c8050), protect (0x4c7f20), attack_zone (0x4c7d10), attack
//       (0x682ae0)
//   {ev:"msgbox", t}                          a message box closed at once
//   {ev:"advisor", t}                         a Show Advisor box with
//       pause_script closed at once
//
// With CLOSE_BOXES the script's message boxes are closed as soon as they
// suspend the script (what a player clicking OK at once does): the
// SC_MessageBox atom 0x6ea810 goes on when its +0x2d (closed) is set while
// +0x2c (shown) is set. Without it the first box stops the script for good
// in an unattended run. Show Advisor with pause_script waits the same way
// (eAtom_show_advisor, body 0x6e6da0: +0x2c waiting, +0x2d closed, set by
// the box's close event 0x6ddd35 in 0x6e7010), so it is closed too.
'use strict';
const CLOSE_BOXES = true;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-quests.jsonl', 'w');
const emit = (o) => { out.write(JSON.stringify(o) + '\n'); out.flush(); };

const sc = Process.getModuleByName('scene.dll');
const exe = Process.enumerateModules()[0].base;
const at = (va) => exe.add(va - 0x400000);
let qc = null;
Interceptor.attach(sc.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ'), { onEnter() { qc = this.context.ecx; } });
const now = () => (qc ? qc.add(0x40).readU32() : -1);

// MSVC 8 std::string: 4-byte allocator first, then the 16-byte buffer or
// pointer, size, capacity.
function str(p) {
  for (const off of [4, 0]) {
    try {
      const size = p.add(off + 0x10).readU32(), cap = p.add(off + 0x14).readU32();
      if (size > 200 || cap < size || cap > 4096) continue;
      const s = cap < 16 ? p.add(off).readUtf8String(size) : p.add(off).readPointer().readUtf8String(size);
      if (/^[\x20-\x7e]*$/.test(s)) return s;
    } catch (e) { }
  }
  return '?';
}

const seen = new Map();
Interceptor.attach(at(0x669310), {
  onEnter() { this.q = this.context.ecx; },
  onLeave() {
    const q = this.q;
    const st = q.add(8).readU8() + ':' + q.add(0xc).readU32();
    const key = q.toString();
    if (seen.get(key) !== st) {
      seen.set(key, st);
      emit({ ev: 'quest', t: now(), name: str(q.add(0x1c)), launched: q.add(8).readU8(), result: q.add(0xc).readU32() });
    }
  },
});
for (const [va, kind] of [[0x4c8050, 'waypoint'], [0x4c7f20, 'protect'], [0x4c7d10, 'attack_zone'], [0x682ae0, 'attack']]) {
  Interceptor.attach(at(va), { onEnter() { emit({ ev: 'order', t: now(), kind }); } });
}
if (CLOSE_BOXES) {
  Interceptor.attach(at(0x6ea810), { onEnter() {
    const a = this.context.ecx;
    if (a.add(0x2c).readU8() && !a.add(0x2d).readU8()) { a.add(0x2d).writeU8(1); emit({ ev: 'msgbox', t: now() }); }
  } });
  Interceptor.attach(at(0x6e6da0), { onEnter() {
    const a = this.context.ecx;
    if (a.add(0x2c).readU8() && !a.add(0x2d).readU8()) { a.add(0x2d).writeU8(1); emit({ ev: 'advisor', t: now() }); }
  } });
}
setInterval(() => emit({ ev: 'tick', t: now() }), 10000);
send({ quests: 'recording' });
