// Record the AI behaviour cadence, its synced draws and the motive counts
// (docs/gameplay.md sections 3.4 to 3.6 and 8.1). Load once a mission is in
// GameStateLevel, before unpause.js, so the first quants are seen.
//
// Writes <tmp>/m2oracle-<pid>-behaviour.jsonl, one object per line; floats
// are raw u32 bits, pointers hex strings, rng = [state, counter] of
// xRnd::randomizer, now = eQuantImpl::current (game ms):
//   {ev:"first", b, owner, name, now, rng, ns, cs, period}      0x4b6aac
//   {ev:"first_secs", b, secs, rng}                             0x4b6b13
//   {ev:"first_set", b, now, deadline}                          0x4b6b18
//   {ev:"cadence", b, now, deadline, force, freq, fix1, rng}    0x4b68c5
//   {ev:"update", b, now, rng}                                  0x4b6780
//   {ev:"cadence_set", b, now, deadline, speeds, period}        0x4b696c
//   {ev:"ask", b, now, rng, elixir, exit, askd, safety, stimer, ask} 0x4b63fe
//   {ev:"ask_period", b, period, timer, rng}                    0x4b6447
//   {ev:"crazy", b, crazy, rng}  {ev:"crazy_pass", b}           0x4e64b2 / 0x4e651c
//   {ev:"sos", unit, sos, rng}   {ev:"sos_pass", unit}          0x4b6e6b / 0x4b6ebd
//   {ev:"count", m, now, before:{...}, after:{...}}             0x4f1320
//   {ev:"safety", b, now, before:{...}, after:{...}, timer}     0x4b6290
// Only reads memory.
'use strict';
const MAX = 400000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-behaviour.jsonl', 'w');
const at = (a) => ptr(a); // Majesty2.exe is not relocated (image base 0x400000)
const u32 = (p, off) => p.add(off).readU32();
const u8 = (p, off) => p.add(off).readU8();
const now = () => at(0x87d090).readPointer().readU32();
const rngObj = () => at(0x87d0d0).readPointer().readPointer();
const rng = () => { const r = rngObj(); return [r.readU32(), r.add(4).readU32()]; };
const hex = (p) => p.toString();
function stdString(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
// Entity def name: xEntity::eEntity raw id (+0x84, a std::string).
const nameOf = (e) => (e.isNull() ? null : stdString(e.add(0x84)));
let qc = null; // eQuantControl, for the speed stack
Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { qc = this.context.ecx; } });
const speeds = () => { if (qc === null) return -1; const b = qc.add(0x28).readPointer(); return b.isNull() ? 0 : qc.add(0x2c).readPointer().sub(b).toInt32() >> 4; };

let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);

// H1: first quant, before the first-deadline draw (esi = Behaviour).
Interceptor.attach(at(0x4b6aac), function () {
  const b = this.context.esi, o = b.add(0x14).readPointer();
  log({ ev: 'first', b: hex(b), owner: hex(o), name: nameOf(o), now: now(), rng: rng(), ns: u32(b, 0x60), cs: u32(b, 0x64), period: at(0xabed1c).readU32() });
});
// H2: the secs argument of the timer set (call 0x420760, [esp] = secs).
Interceptor.attach(at(0x4b6b13), function () {
  log({ ev: 'first_secs', b: hex(this.context.esi), secs: this.context.esp.readU32(), rng: rng() });
});
// After the set: the deadline at +0x44 (fld [0xabed7c], 6 bytes).
Interceptor.attach(at(0x4b6b18), function () {
  const b = this.context.esi;
  log({ ev: 'first_set', b: hex(b), now: now(), deadline: u32(b, 0x44) });
});
// H3: cadence draw (the gate has passed).
Interceptor.attach(at(0x4b68c5), function () {
  const b = this.context.esi;
  log({ ev: 'cadence', b: hex(b), now: now(), deadline: u32(b, 0x44), force: u8(b, 0x31), freq: at(0xabed4c).readU32(), fix1: at(0xabee0c).readU8(), rng: rng() });
});
// H4: update start (ecx = Behaviour).
Interceptor.attach(at(0x4b6780), function () {
  log({ ev: 'update', b: hex(this.context.ecx), now: now(), rng: rng() });
});
// The next deadline as the cadence stores it to +0x44 (eax at 0x4b696c; the
// hook covers that mov and the fldcw only, 0x4b6973 is a branch target).
Interceptor.attach(at(0x4b696c), function () {
  const b = this.context.esi;
  log({ ev: 'cadence_set', b: hex(b), now: now(), deadline: this.context.eax.toUInt32(), speeds: speeds(), period: at(0xabed1c).readU32() });
});
// H5: everyday ask-jitter draw.
Interceptor.attach(at(0x4b63fe), function () {
  const b = this.context.esi;
  log({ ev: 'ask', b: hex(b), now: now(), rng: rng(), elixir: u32(b, 0x48), exit: u32(b, 0x4c), askd: u32(b, 0x50), safety: u8(b, 0x34), stimer: u32(b, 0x40), ask: at(0xabedac).readU32() });
});
// The ask period passed to the periodic timer at +0x50 (call 0x48f760).
Interceptor.attach(at(0x4b6447), function () {
  const b = this.context.esi;
  log({ ev: 'ask_period', b: hex(b), period: this.context.esp.readU32(), timer: u32(b, 0x50), rng: rng() });
});
// H6: hero crazy check; its draw is at 0x4e64c8, the attack path continues at
// 0x4e6512 (hooked at its 5-byte call 0x4e651c, edi = HeroBehaviour).
Interceptor.attach(at(0x4e64b2), function () {
  const b = this.context.ecx;
  log({ ev: 'crazy', b: hex(b), crazy: u32(b, 0x230), rng: rng() });
});
Interceptor.attach(at(0x4e651c), function () { log({ ev: 'crazy_pass', b: hex(this.context.edi) }); });
// H7: building SOS draw (edi = Unit extender); the reaction path continues at
// 0x4b6eb4 (hooked at its 5-byte call 0x4b6ebd).
Interceptor.attach(at(0x4b6e6b), function () {
  const unit = this.context.edi;
  log({ ev: 'sos', unit: hex(unit), sos: u32(unit, 0x24), rng: rng() });
});
Interceptor.attach(at(0x4b6ebd), function () { log({ ev: 'sos_pass', unit: hex(this.context.edi) }); });
// H8: Motivator count, before and after (0x4f1320, ends in a jump to 0x4f1220).
function motivator(m) {
  return {
    cur: u32(m, 0x18), max: [u32(m, 0x20), u32(m, 0x24)], cnt: [u32(m, 0x28), u32(m, 0x2c)],
    vb: [0, 1].map((i) => [u32(m, 0x34 + i * 0x14), u32(m, 0x38 + i * 0x14), u32(m, 0x3c + i * 0x14), u8(m, 0x40 + i * 0x14), u8(m, 0x41 + i * 0x14)]),
    refresh: [u8(m, 0x58), u8(m, 0x59)], factor: [u32(m, 0x5c), u32(m, 0x60)],
  };
}
Interceptor.attach(at(0x4f1320), {
  onEnter() { this.m = this.context.ecx; this.before = motivator(this.m); this.t = now(); },
  onLeave() { log({ ev: 'count', m: hex(this.m), now: this.t, before: this.before, after: motivator(this.m) }); },
});
// H9: enter safety mode.
function safetyState(b) { return { safety: u8(b, 0x34), locked: u8(b, 0x35), stimer: u32(b, 0x40), cs: u32(b, 0x64) }; }
Interceptor.attach(at(0x4b6290), {
  onEnter() { this.b = this.context.ecx; this.before = safetyState(this.b); this.t = now(); },
  onLeave() { log({ ev: 'safety', b: hex(this.b), now: this.t, before: this.before, after: safetyState(this.b), timer: at(0xabeddc).readU32() }); },
});
send({ record_behaviour: true });
