// Record every building's brownie (Game::Utils::Brownie at Building +0x28,
// docs/gameplay.md 6.9): at most once a wall-clock second per building, its
// mood (Brownie +8) and repair factor (+0x18), read after the per-building
// quant 0x4c9150 (ECX = the brownie, +0x1c = the owner). Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-mood.jsonl:
//   {wall, e, n, mood, f}
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-mood.jsonl', 'w');
function stdString(s) { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; } }
const last = {};
let n = 0;
Interceptor.attach(ptr(0x4c9150), {
  onEnter() { this.b = this.context.ecx; },
  onLeave() {
    const b = this.b; const e = b.add(0x1c).readPointer(); const k = e.toString();
    const now = Date.now(); if (last[k] && now - last[k] < 1000) return; last[k] = now;
    out.write(JSON.stringify({ wall: now, e: k, n: stdString(e.add(0x84)), mood: b.add(8).readFloat(), f: b.add(0x18).readFloat() }) + '\n');
    if (++n % 20 == 0) out.flush();
  },
});
send({ mood: 'recording' });
