// Record how tasks are chosen (docs/gameplay.md sections 4.1.3 and 8.2.1):
// the candidate ranking inside Task::Evaluate (0x426f90), the walk that
// tries the ranked candidates, and ChooseBest (0x427c40) across task kinds.
// Load once a mission is in GameStateLevel. Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-tasks.jsonl, one object per line; floats are
// raw u32 bits, pointers hex strings:
//   {ev:"rank", task, id, n, before:[[score, cand]...], after:[...],
//    walk:[[index, slot16, tried, result]...]}
//       before/after = the (score, candidate) pairs around the sort call
//       (0x4270ce / 0x4270d3); walk = each index the loop reached
//       (0x4270dc): slot16 = vt[16] answered true (0x4270ef), tried = vt[21]
//       was called (0x4270fb), result = the task vt[21] returned (0x427115,
//       "0x0" = none)
//   {ev:"choose", entries:[[proto, id, arg, offer, allure]...], index, best}
//       one per ChooseBest: each prototype entry, the offer its Evaluate
//       returned (0x427c80, "0x0" = none) with the offer's allure (+4), and
//       the chosen index / offer at the return
'use strict';
const MAX = 200000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-tasks.jsonl', 'w');
const at = (a) => ptr(a);
const u = (p) => p.readU32();
const hex = (p) => p.toString();
let n = 0, buf = [];
const emit = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const pairs = (b, e) => { const a = []; for (let p = b; !p.isNull() && p.compare(e) < 0; p = p.add(8)) a.push([u(p), hex(p.add(4).readPointer())]); return a; };
// A task's id: vt[4] is `mov eax, imm32; ret` returning the id literal; read
// the immediate instead of calling it (no calls from hooks).
const ids = {};
function taskId(task) {
  try {
    const f = task.readPointer().add(0x10).readPointer();
    const k = f.toString();
    if (k in ids) return ids[k];
    let id = null;
    if (f.readU8() === 0xb8 && f.add(5).readU8() === 0xc3) id = ptr(f.add(1).readU32()).readCString();
    ids[k] = id;
    return id;
  } catch (e) { return null; }
}
const ev = {}; // per thread: the Evaluate in progress
Interceptor.attach(at(0x4270ce), function () {
  const sp = this.context.esp, task = this.context.edi;
  const b = sp.readPointer(), e = sp.add(4).readPointer();
  ev[this.threadId] = { ev: 'rank', task: hex(task), id: taskId(task), n: sp.add(8).readU32(), before: pairs(b, e), walk: [] };
});
Interceptor.attach(at(0x4270d3), function () {
  const r = ev[this.threadId]; if (!r) return;
  r.after = pairs(this.context.esi, this.context.ebx);
});
const step = (tid, i) => { const r = ev[tid]; if (!r) return null; let w = r.walk[r.walk.length - 1]; if (!w || w[0] !== i) { w = [i, 0, 0, null]; r.walk.push(w); } return w; };
Interceptor.attach(at(0x4270dc), function () { step(this.threadId, this.context.ebp.toInt32()); });
Interceptor.attach(at(0x4270ef), function () { const w = step(this.threadId, this.context.ebp.toInt32()); if (w) w[1] = 1; });
Interceptor.attach(at(0x4270fb), function () { const w = step(this.threadId, this.context.ebp.toInt32()); if (w) w[2] = 1; });
Interceptor.attach(at(0x427115), function () { const w = step(this.threadId, this.context.ebp.toInt32()); if (w) w[3] = hex(this.context.eax); });
// The end of the walk (0x427122, also reached with no pairs): emit.
Interceptor.attach(at(0x427122), function () { const r = ev[this.threadId]; if (r) { delete ev[this.threadId]; emit(r); } });

// ChooseBest 0x427c40 (out task**, vector of {arg, prototype} pairs, &index).
const cb = {};
Interceptor.attach(at(0x427c40), {
  onEnter(a) { cb[this.threadId] = { entries: [], outp: a[0], idxp: a[2] }; },
  onLeave() {
    const r = cb[this.threadId]; if (!r) return;
    delete cb[this.threadId];
    let best = null, index = null;
    try { best = hex(r.outp.readPointer()); index = r.idxp.readS32(); } catch (x) {}
    emit({ ev: 'choose', entries: r.entries, index, best });
  },
});
// After each prototype's Evaluate (0x427c80): eax = &offer, ebx = entry.
Interceptor.attach(at(0x427c80), function () {
  const r = cb[this.threadId]; if (!r) return;
  const ent = this.context.ebx, proto = ent.add(4).readPointer();
  const offer = this.context.eax.readPointer();
  r.entries.push([hex(proto), taskId(proto), hex(ent.readPointer()), hex(offer), offer.isNull() ? null : u(offer.add(4))]);
});
send({ record_tasks: true });
