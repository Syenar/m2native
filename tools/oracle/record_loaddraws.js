// Count the synced draws of the render and scene helpers by their callers
// (docs/missions.md §8.2, the level-load rows), so the port can make them:
//   scene 0x10013300  periodic random start (draws when its 2nd argument is
//                     set; reached from 0x10013410, whose callers are
//                     eSkeleton::ViewVolumeUpdate, eZones::Quant,
//                     eSimulatorRigidBody::SimulateBody, xHelper::eTrigger::
//                     Quant, 0x10049cc0 and 0x1006d5a0)
//   render 0x100134f0 sprite animation random phase (from eSprite::
//                     ApplyAnimation when its argument has bit 0x40)
//   render 0x10014db0 eSprite::MakeInstance (random phase and, with flag
//                     0x400, a random start)
// Each draw is charged to the first two return addresses of the backtrace.
// Lines of <tmp>/m2oracle-<pid>-loaddraws.jsonl, every 5 s of real time:
//   {t, site:{caller:n,...},...}  (cumulative; t is the game time in ms)
// Load right after attaching, before the mission starts. Only reads memory.
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-loaddraws.jsonl', 'w');
const nowPtr = ptr(0x87d090);
const now = () => { const q = nowPtr.readPointer(); return q.isNull() ? -1 : q.readU32(); };
const rebase = (mod, a) => Process.getModuleByName(mod).base.add(a - 0x10000000);
const name = (p) => {
  const m = Process.findModuleByAddress(p);
  return m ? m.name + ':0x' + p.sub(m.base).add(m.name === 'Majesty2.exe' ? 0x400000 : 0x10000000).toString(16) : p.toString();
};
const counts = {};
function charge(site, ctx) {
  const bt = Thread.backtrace(ctx, Backtracer.FUZZY).slice(0, 2).map(name).join('<');
  const s = counts[site] || (counts[site] = {});
  s[bt] = (s[bt] || 0) + 1;
}
Interceptor.attach(rebase('scene.dll', 0x10013300), {
  onEnter(args) {
    // __thiscall (this, float period, char random): the flag is the 2nd stack word.
    if ((this.context.esp.add(8).readU32() & 0xff) !== 0) charge('scene:0x10013300', this.context);
  },
});
Interceptor.attach(rebase('render.dll', 0x100134f0), {
  onEnter() {
    if (this.context.ecx.add(0xc).readU32() !== 0) charge('render:0x100134f0', this.context);
  },
});
Interceptor.attach(rebase('render.dll', 0x10014db0), {
  onEnter() { charge('render:0x10014db0', this.context); },
});
setInterval(() => {
  out.write(JSON.stringify(Object.assign({ t: now() }, counts)) + '\n');
  out.flush();
}, 5000);
