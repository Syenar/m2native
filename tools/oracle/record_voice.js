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
//       zero: the empty tag (0xa13450 and the rest equal it when empty) [I]}
// (0xa1340c / 0xa13408 hold the channels' name tags, not the records:
// the records' state is in the ch_* lines below.)
// The key argument is read as a pointer to an MSVC std::string (28 bytes:
// +4 buffer or pointer, +0x18 capacity) and, failing that, as the string
// itself on the stack [I: 0x49cfa0 passes its parameter on].
const DIR = Process.getTmpDir();
const out = new File(DIR + '/m2oracle-' + Process.id + '-voice.jsonl', 'a');
const T0 = Date.now();
const log = (o) => { o.t = Date.now() - T0; out.write(JSON.stringify(o) + '\n'); out.flush(); };
const u32 = (a) => { try { return ptr(a).readU32(); } catch (e) { return null; } };
const hex = (v) => (v === null ? null : '0x' + (v >>> 0).toString(16));
let zero = null;
function state() {
  const m8 = u32(0xa13450), mc = u32(0xa13454);
  let r18 = null; try { r18 = ptr(0xa13468 + 0x18).readFloat(); } catch (e) {}
  return { m8: hex(m8), mc: hex(mc), r8: hex(u32(0xa13470)), r18, zero };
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
// The music manager's channel records (0x88 bytes; 0x495860 finds one by
// its name tag) [O, REA rest-b 0x495200, 0x494af0, 0x494b80, 0x495e50]:
// +0x68 the xMusic::Play handle (-1 = quiet, what 0x4947f0 reads), set by
// the track start 0x495200 and cleared by the end notice 0x494af0(handle)
// (sent to every channel by the manager's event 0x2723 when its data byte
// is non-zero) or the stop 0x494b80.
//   {ev:"ch_play", ch, h}               0x495200 exit (it runs every frame;
//                                       logged when a handle was stored)
//   {ev:"ch_end", ch, arg, h, after}    0x494af0 entry/exit (logged when the
//                                       record's handle is not -1)
//   {ev:"ch_stop", ch, h}               0x494b80 entry (handle not -1)
//   {ev:"mus_ev", w}                   0x495e50 entry for event 0x2723
const h68 = (c) => { try { return c.add(0x68).readS32(); } catch (e) { return null; } };
attach(0x495200, { onEnter() { this.c = this.context.ecx; }, onLeave() { const h = h68(this.c); if (h !== -1 && h !== null) log({ ev: 'ch_play', ch: this.c.toString(), h }); } });
attach(0x494af0, {
  onEnter(args) { this.c = this.context.ecx; this.h = h68(this.c); this.a = args[0].toInt32(); },
  onLeave() { if (this.h !== -1) log({ ev: 'ch_end', ch: this.c.toString(), arg: this.a, h: this.h, after: h68(this.c) }); },
});
attach(0x494b80, { onEnter() { const c = this.context.ecx; const h = h68(c); if (h !== -1) log({ ev: 'ch_stop', ch: c.toString(), h }); } });
// eEvent's layout was not read from REA [I]: the entry logs the event's
// first 16 bytes whenever one of its first four dwords is 0x2723.
attach(0x495e50, { onEnter(args) { try { const e = args[0]; const w = [0, 4, 8, 12].map((o) => e.add(o).readU32()); if (w.indexOf(0x2723) >= 0) log({ ev: 'mus_ev', w: w.map(hex) }); } catch (e) {} } });
// audio.dll's music manager (xAudio::xMusic::eManager) [O, REA
// audio-decomp]: each 0x2722 tick 0x1000f710 polls its slots (0x40 bytes;
// +0xc the Miles stream, +0x3c paused, +0x3d playing) through 0x1000ef10,
// which sends the end notice 0x2723 {1, id} once the wrapper (mss.dll
// 0x10002230: AIL_stream_status == 4) says a stream stopped. Events 0x12 /
// 0x13 set the manager's bytes +0x29 / +0x28 (HandleEvent 0x1000ffa0);
// when both are set 0x1000fc90 resumes every slot (0x1000f230), else
// 0x1000f4a0 suspends every slot: position saved, stream closed, +0xc = 0,
// so no end is ever polled while suspended.
//   {ev:"mus_suspend"|"mus_resume_all", flags}  0x1000f4a0 / 0x1000fc90 entry
//   {ev:"mus_slot_end"}                        0x1000eec0 entry (end paths)
//   {ev:"mus_act", id, val, flags}             HandleEvent entry, ids 0x12 / 0x13
// flags = the manager's +0x28 / +0x29 (EAX or this+... read at the event).
try {
  const am = Process.getModuleByName('audio.dll');
  const rva = (a) => am.base.add(a - 0x10000000);
  let mgr = null;
  const fl = () => { try { return mgr ? [mgr.add(0x28).readU8(), mgr.add(0x29).readU8()] : null; } catch (e) { return null; } };
  Interceptor.attach(rva(0x1000ffa0), { onEnter(args) { try { const id = args[0].readU32(); if (id === 0x12 || id === 0x13) { mgr = this.context.ecx; let v = null; try { v = args[0].add(4).readPointer().readU8(); } catch (e) {} log({ ev: 'mus_act', id, val: v, flags: fl() }); this.l = true; } } catch (e) {} }, onLeave() { if (this.l) log({ ev: 'mus_act_after', flags: fl() }); } });
  Interceptor.attach(rva(0x1000f4a0), { onEnter() { log({ ev: 'mus_suspend', flags: fl() }); } });
  Interceptor.attach(rva(0x1000fc90), { onEnter() { log({ ev: 'mus_resume_all', flags: fl() }); } });
  Interceptor.attach(rva(0x1000eec0), { onEnter() { log({ ev: 'mus_slot_end' }); } });
} catch (e) { send({ voice_audio_err: String(e) }); }
// The empty tag: both message slots hold it once nothing waits or speaks;
// taken from the first state where they are equal [I].
const zt = setInterval(() => { const a = u32(0xa13450), b = u32(0xa13454); if (a !== null && a === b) { zero = hex(a); clearInterval(zt); } }, 200);
send({ voice_recorder: DIR + '/m2oracle-' + Process.id + '-voice.jsonl' });
