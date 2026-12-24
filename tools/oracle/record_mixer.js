// Find Miles' inner mix loop: the mixer (mss32.dll 0x21130720, fastcall,
// edx = the sample; REA decompile-all of mss32.dll) calls it through the
// function pointer at sample +0x72c, which no code in mss32.dll writes
// (docs/audio.md "Gaps"). This logs each distinct pointer as module +
// offset, with the sample's 16.16 fraction (+0xcc), its gains (+0xd0,
// +0xd4) and the flags argument of the first call through it, to
// <tmp>/m2oracle-<pid>-mixer.log. Load once a sound plays.
'use strict';
const DIR = Process.getTmpDir ? Process.getTmpDir() : '.';
const f = new File(DIR + '/m2oracle-' + Process.id + '-mixer.log', 'w');
const mss = Process.getModuleByName('mss32.dll');
const where = (p) => { const m = Process.findModuleByAddress(p); return m ? m.name + '+0x' + p.sub(m.base).toString(16) + ' (static 0x' + p.sub(m.base).add(m.name.toLowerCase() === 'mss32.dll' ? 0x21100000 : 0).toString(16) + ')' : p.toString(); };
f.write('mss32.dll at ' + mss.base + '\n');
const seen = new Map();
let calls = 0;
Interceptor.attach(mss.base.add(0x30720), {
  onEnter() {
    calls++;
    const s = this.context.edx;
    let fn;
    try { fn = s.add(0x72c).readPointer(); } catch (e) { return; }
    const k = fn.toString();
    if (seen.has(k)) { seen.set(k, seen.get(k) + 1); return; }
    seen.set(k, 1);
    f.write('loop ' + where(fn) + ' first at mixer call ' + calls + ' frac ' + s.add(0xcc).readU32() + '\n');
    f.flush();
    let logged = 0;
    Interceptor.attach(fn, {
      onEnter() {
        if (logged++ >= 4) return;
        // The mixer's call: (src**, frac*, src_end, dst**, dst_end, gainL*, gainR*, step, 0, 0, flags, x).
        const st = this.context.esp;
        const arg = (i) => st.add(4 + 4 * i).readU32();
        f.write('  args at ' + where(fn) + ': step 0x' + arg(7).toString(16) + ' flags 0x' + arg(10).toString(16) + ' gainL ' + ptr(arg(5)).readS32() + ' gainR ' + ptr(arg(6)).readS32() + '\n');
        f.flush();
      },
    });
  },
});
setInterval(() => { f.write('counts ' + JSON.stringify([...seen.entries()].map(([k, n]) => [where(ptr(k)), n])) + ' of ' + calls + '\n'); f.flush(); }, 10000);
