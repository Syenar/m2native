// The advisor's two voice notifiers [O, REA rest-b 0x49c630, 0x49cab0,
// 0x49cbb0, 0x49c8a0, 0x49ce20]: which row lines the game takes, holds and
// plays, and what holds them back. Entry/exit hooks only; reads memory.
// Load after unpause.js.
//
// Lines of <tmp>/m2oracle-<pid>-voice.jsonl (t = Date.now() - start, ms):
//   {ev:"msg_add", key, st}    0x49c630 entry (message line; ecx 0xa13448)
//   {ev:"row_add", key, st, after}  0x49ce20 entry / exit (row line;
//                              ecx 0xa13468); after = state at exit
//   {ev:"msg_upd"|"row_upd", at:"in"|"out", st}  0x49cbb0 / 0x49c8a0,
//                              logged only when the state differs from the
//                              last line of that kind (they run each frame)
//   {ev:"box", st}             0x5de9e0 entry (the message box is told)
// st = {m8, mc: the message notifier's +8 (0xa13450) / +0xc (0xa13454),
//       r8: the row notifier's +8 (0xa13470), r18: its +0x18 (f32),
//       zero: the empty tag (0xa13450 and the rest equal it when empty) [I],
//       ch_row / ch_msg: +0x68 of the channels at 0xa1340c / 0xa13408
//       (-1 = quiet, 0x4947f0)}
// The key argument is read as a pointer to an MSVC std::string (28 bytes:
// +4 buffer or pointer, +0x18 capacity) and, failing that, as the string
// itself on the stack [I: 0x49cfa0 passes its parameter on].
const DIR = Process.getTmpDir();
const out = new File(DIR + '/m2oracle-' + Process.id + '-voice.jsonl', 'a');
const T0 = Date.now();
const log = (o) => { o.t = Date.now() - T0; out.write(JSON.stringify(o) + '\n'); out.flush(); };
const u32 = (a) => { try { return ptr(a).readU32(); } catch (e) { return null; } };
const hex = (v) => (v === null ? null : '0x' + (v >>> 0).toString(16));
const chan = (a) => { try { return ptr(a).readPointer().add(0x68).readS32(); } catch (e) { return null; } };
let zero = null;
function state() {
  const m8 = u32(0xa13450), mc = u32(0xa13454);
  let r18 = null; try { r18 = ptr(0xa13468 + 0x18).readFloat(); } catch (e) {}
  return { m8: hex(m8), mc: hex(mc), r8: hex(u32(0xa13470)), r18, zero, ch_row: chan(0xa1340c), ch_msg: chan(0xa13408) };
}
function stdstr(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; }
}
function key(ctx, args) {
  let k = null;
  try { k = stdstr(args[0]); } catch (e) {}
  if (k === null || k.length > 200) { try { k = stdstr(ctx.esp.add(4)); } catch (e) {} }
  return k;
}
function attach(a, cb) { try { Interceptor.attach(ptr(a), cb); } catch (e) { send({ voice_attach_err: a.toString(16), e: String(e) }); } }
attach(0x49c630, { onEnter(args) { log({ ev: 'msg_add', key: key(this.context, args), st: state() }); } });
attach(0x49ce20, {
  onEnter(args) { this.k = key(this.context, args); this.st = state(); },
  onLeave() { log({ ev: 'row_add', key: this.k, st: this.st, after: state() }); },
});
const last = {};
function upd(name) {
  return {
    onEnter() { const s = state(); const j = JSON.stringify(s); if (last[name + 'in'] !== j) { last[name + 'in'] = j; log({ ev: name, at: 'in', st: s }); } },
    onLeave() { const s = state(); const j = JSON.stringify(s); if (last[name + 'out'] !== j) { last[name + 'out'] = j; log({ ev: name, at: 'out', st: s }); } },
  };
}
attach(0x49cbb0, upd('msg_upd'));
attach(0x49c8a0, upd('row_upd'));
attach(0x5de9e0, { onEnter() { log({ ev: 'box', st: state() }); } });
// The empty tag: both message slots hold it once nothing waits or speaks;
// taken from the first state where they are equal [I].
const zt = setInterval(() => { const a = u32(0xa13450), b = u32(0xa13454); if (a !== null && a === b) { zero = hex(a); clearInterval(zt); } }, 200);
send({ voice_recorder: DIR + '/m2oracle-' + Process.id + '-voice.jsonl' });
