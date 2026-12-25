// Record what enters and leaves the kingdoms' SpellBooks (kingdom +0x20,
// Game::Magic::SpellBook: count +4, StackArray<eTag,50> items +8). Load it
// in the main menu, BEFORE startmission.js, so the mission load is seen.
// Only reads memory.
//
// Writes <tmp>/m2oracle-<pid>-spellbook.jsonl, one object per line:
//   {ev:"read", t, book, phase:"enter"|"leave", n, tags}
//       SpellBook::Read 0x4dd6c0 (vt+4; Kingdom::Read 0x6568b0 calls it
//       for a `spellbook` block): the book's tags on entry and on return
//   {ev:"add", t, book, tag, known, n0, n1, ret}
//       SpellBook::Add 0x4dd3d0 ([esp+4] -> eTag*): known = the spell table
//       lookup 0x4ddda0 ran and returned non-null; n0 / n1 the count
//       before / after; ret = the caller (0x4dd84c the reader, 0x455919
//       the level start 0x4556d0, 0x6dd348 the regal_artefact atom)
//   {ev:"invent", t, book, n0, n1}      0x4dd4a0 (research adds)
//   {ev:"drop", t, book, n0, n1}        0x4dd5f0 (removal)
//   {ev:"ctor", t, book}                SpellBook default ctor 0x4dd2b0
//       (its 0x4dd1d0 fill is logged as the count on the next event)
'use strict';
const MAX = 20000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-spellbook.jsonl', 'w');
let n = 0, buf = [];
const log = (o) => { if (n++ < MAX) buf.push(JSON.stringify(o)); };
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 1000);
const t0 = Date.now();
const now = () => Date.now() - t0;
const at = (a) => ptr(a);
function str(s) {
  try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (x) { return null; }
}
const tagName = (t) => (t.isNull() ? null : str(t.add(0xc)));
function tags(book) {
  const r = [];
  try {
    const c = book.add(4).readU32();
    for (let i = 0; i < c && i < 50; i++) r.push(tagName(book.add(8 + 4 * i).readPointer()));
  } catch (x) { /* skip */ }
  return r;
}
const count = (book) => { try { return book.add(4).readU32(); } catch (x) { return null; } };

Interceptor.attach(at(0x4dd6c0), {
  onEnter() { this.b = this.context.ecx; log({ ev: 'read', t: now(), book: this.b.toString(), phase: 'enter', n: count(this.b), tags: tags(this.b) }); },
  onLeave() { log({ ev: 'read', t: now(), book: this.b.toString(), phase: 'leave', n: count(this.b), tags: tags(this.b) }); },
});
const known = {};
Interceptor.attach(at(0x4ddda0), {
  onLeave(ret) { known[Process.getCurrentThreadId()] = !ret.isNull(); },
});
Interceptor.attach(at(0x4dd3d0), {
  onEnter() {
    this.b = this.context.ecx;
    delete known[Process.getCurrentThreadId()];
    let tag = null;
    try { tag = tagName(this.context.esp.add(4).readPointer().readPointer()); } catch (x) { /* skip */ }
    this.rec = { ev: 'add', t: now(), book: this.b.toString(), tag, n0: count(this.b), ret: '0x' + this.returnAddress.toString(16) };
  },
  onLeave() {
    const id = Process.getCurrentThreadId();
    this.rec.known = id in known ? known[id] : null;
    this.rec.n1 = count(this.b);
    log(this.rec);
  },
});
for (const [a, ev] of [[0x4dd4a0, 'invent'], [0x4dd5f0, 'drop']]) {
  Interceptor.attach(at(a), {
    onEnter() { this.b = this.context.ecx; this.n0 = count(this.b); },
    onLeave() { log({ ev, t: now(), book: this.b.toString(), n0: this.n0, n1: count(this.b), tags: tags(this.b) }); },
  });
}
Interceptor.attach(at(0x4dd2b0), {
  onEnter() { log({ ev: 'ctor', t: now(), book: this.context.ecx.toString() }); },
});
send({ spellbook: 'recording' });
