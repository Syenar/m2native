// Dumps the game's own GUI tree (the GUI:: controls of the Game::Ui
// windows, not xUi) on request, for offline decoding. Append a label line
// to <tmp>/m2oracle-<pid>-gtreq.txt; one JSON line goes to
// <tmp>/m2oracle-<pid>-gtree.jsonl:
//   {label, now, roots: [{a, cls, name, kids: [...]}], raw: {addr: hex}}
// Layout seen in run 39504 [R]: a GUI control holds its name as an MSVC 8
// std::string at +4, its style at +0x20, its class name at +0x3c, its
// parent at +0x58 and its children as a std::vector<Control*> at +0x60.
// Roots are the controls named in ROOTS found from the window on top of the
// window stack (*(*(0xb43ce8+0x1c)+0x44), 0x787b10) by a pointer crawl.
// Each control carries `p`, its property values by name (caption, text,
// visible, left, top, width, height, ...; see props()). Reads memory and
// calls only the property-name lookup 0x77bff0 for names it already has.
// Each root climb guards its parent read: r71-43096 hit an access
// violation at 0xb813020 there and every dump failed until it was wrapped.
'use strict';
const DIR = Process.getTmpDir();
const cls = (o) => { try { const vt = o.readPointer(); if (vt.compare(ptr(0x400000)) < 0 || vt.compare(ptr(0xb00000)) > 0) return null; return vt.sub(4).readPointer().add(0xc).readPointer().add(8).readCString(); } catch (e) { return null; } };
function sstr(p) {
  try {
    const n = p.add(0x14).readU32(), cap = p.add(0x18).readU32();
    if (n > cap || n > 4000 || cap < 15) return null;
    return (cap >= 16 ? p.add(4).readPointer() : p.add(4)).readUtf8String(n);
  } catch (e) { return null; }
}
const hex = (p, n) => { try { return Array.from(new Uint8Array(p.readByteArray(n))).map((b) => (b < 16 ? '0' : '') + b.toString(16)).join(''); } catch (e) { return null; } };
const TEXTY = /Label@GUI|Button|Counter@GUI|Edit@GUI|ScrollText@GUI|TaggedText|ProgressBar@GUI/;
function kids(o) {
  try {
    const b = o.add(0x60).readPointer(), e = o.add(0x64).readPointer();
    const n = e.sub(b).toInt32() >> 2;
    if (b.isNull() || n <= 0 || n > 3000) return [];
    const r = []; for (let i = 0; i < n; i++) r.push(b.add(4 * i).readPointer()); return r;
  } catch (e) { return []; }
}

// Property values [O, REA]: 0x5e0100 reads a component's "width" as
// *(*(comp+0x1720) + 4*id) + 4, the id coming from the property-name
// registry 0xb43c44 (FUN_0077df30) through 0x77bff0 (thiscall, a
// std::string name; returns the id, registering unknown names). Each
// property object's RTTI names its value type.
const RAW = false;
// Children are walked until this many nodes have been seen in one root
// (each root has its own budget: with one budget for the whole dump, r72
// and r74's in-game dumps spent it on the ~130 loaded windows, every one
// `visible` 1 as a property, and GAME_WINDOW came out as a bare node with
// no children [R r74-27080 "prod-list"]).
const MAX_NODES = 8000;
// Roots walked first, in this order (then the top window's own, then the
// rest): what the dumps are usually taken for.
const FIRST = ['GAME_WINDOW', 'ENTITY_CARD', 'SYSTEM_MSG', 'GAME_MSG'];
const NAMES = ['caption', 'text', 'visible', 'enabled', 'left', 'top', 'width', 'height', 'value', 'max_value', 'checked', 'active', 'hint', 'texture', 'font', 'font_color', 'align', 'name', 'state', 'selected', 'count', 'progress', 'down_texture', 'highlight_texture', 'disabled_texture'];
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const propId = new NativeFunction(ptr(0x77bff0), 'int', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
let ids = null; // id -> name
function loadIds() {
  ids = {};
  for (const nm of NAMES) {
    try { const s = Memory.alloc(0x20); strCtor(s, Memory.allocUtf8String(nm)); ids[propId(ptr(0xb43c44), s)] = nm; } catch (e) {}
  }
}
// Property objects carry no RTTI [R run 17976]: ints at +4 (left, top,
// width and height match the .gui files), bools as a byte at +8 (visible),
// strings as a std::string at +0x10 (caption "#uiStdAccept" etc.).
const STRS = new Set(['caption', 'text', 'hint', 'font', 'font_color', 'texture', 'state', 'name', 'align', 'down_texture', 'highlight_texture', 'disabled_texture']);
const BOOLS = new Set(['visible', 'enabled', 'checked', 'active', 'selected']);
function pval(po, nm) {
  try {
    if (STRS.has(nm)) return sstr(po.add(0x10));
    if (BOOLS.has(nm)) return po.add(8).readU8();
    return po.add(4).readS32();
  } catch (e) { return null; }
}
function props(o) {
  const r = {};
  try {
    const t = o.add(0x1720).readPointer();
    if (t.isNull()) return r;
    for (const id in ids) {
      const po = t.add(4 * id).readPointer();
      if (!po.isNull()) r[ids[id]] = pval(po, ids[id]);
    }
  } catch (e) { r.err = String(e); }
  return r;
}
// Roots: a breadth-first crawl over pointers and pointer vectors from the
// top window (3000 objects), each GUI:: object climbed to its root.
let cachedRoots = null, cachedTop = null; // recrawled when the top window changes
function deepRoots(top) {
  const seen = new Set([top.toString()]), q = [top], roots = new Map();
  let n = 0;
  const want = (c) => c && /GUI@@|@Ui@Game@@|@Game@@/.test(c);
  const push = (v) => { const c = cls(v); if (!want(c)) return; if (/@GUI@@$/.test(c)) { let r = v; for (let i = 0; i < 40; i++) { let p; try { p = r.add(0x58).readPointer(); } catch (e) { break; } const pc = cls(p); if (!pc || !/@GUI@@$/.test(pc)) break; r = p; } roots.set(r.toString(), r); } if (!seen.has(v.toString())) { seen.add(v.toString()); q.push(v); } };
  while (q.length && n++ < 3000) {
    const o = q.shift();
    for (let off = 4; off < 0x300; off += 4) {
      let v; try { v = o.add(off).readPointer(); } catch (e) { break; }
      push(v);
      try {
        const e = o.add(off + 4).readPointer(), cp = o.add(off + 8).readPointer(), len = e.sub(v).toInt32();
        if (!v.isNull() && len > 0 && len <= 1600 && len % 4 === 0 && cp.compare(e) >= 0 && cp.sub(v).toInt32() < 0x10000) for (let i = 0; i < len / 4; i++) push(v.add(4 * i).readPointer());
      } catch (e) {}
    }
  }
  return [...roots.values()];
}
function dump(label) {
  if (!ids) loadIds();
  const top = ptr(0xb43ce8).add(0x1c).readPointer().add(0x44).readPointer();
  // Crawl from the top window to GUI:: controls without a GUI parent.
  const roots = new Map(), seen = new Set(), q = [[top, 0]];
  while (q.length && seen.size < 4000) {
    const [o, d] = q.shift();
    if (seen.has(o.toString())) continue; seen.add(o.toString());
    for (let off = 4; off < 0x300; off += 4) {
      let v; try { v = o.add(off).readPointer(); } catch (e) { break; }
      const c = cls(v);
      if (!c) continue;
      if (/@GUI@@$/.test(c)) {
        // climb to the root
        let r = v; for (let i = 0; i < 40; i++) { let p; try { p = r.add(0x58).readPointer(); } catch (e) { break; } const pc = cls(p); if (!pc || !/@GUI@@$/.test(pc)) break; r = p; }
        roots.set(r.toString(), r);
      } else if (d < 3 && /@Ui@Game@@$/.test(c)) q.push([v, d + 1]);
    }
  }
  const raw = {}; let nodes = 0, inRoot = 0;
  function walk(o, d) {
    nodes++; inRoot++;
    const c = cls(o);
    const n = { a: o.toString(), cls: c ? c.replace(/^\.\?AV|@@$/g, '') : null, name: sstr(o.add(4)), p: c && /@GUI@@$/.test(c) ? props(o) : undefined };
    // GUI::Label (ctor 0x7c9460) keeps the shown, localized text as a
    // std::string at +0x1870 and its alignment at +0x1834 [R run 17976:
    // the quest log's "Quest Log", "Eliminate the Threat", "Active"].
    if (c && /Label@GUI@@$/.test(c)) { n.text = sstr(o.add(0x1870)); n.align = sstr(o.add(0x1834)); }
    // UpdateRect 0x7bd220 caches the absolute frame (left - left_border,
    // top - top_border, width, height) at +0x1784 and the client origin at
    // +0x1794: what is drawn, where `left` (the property) may differ.
    if (c && /@GUI@@$/.test(c)) { try { n.r = [0, 1, 2, 3].map((i) => o.add(0x1784 + 4 * i).readS32()); n.rc = [0, 1].map((i) => o.add(0x1794 + 4 * i).readS32()); } catch (e) {} }
    if (RAW) raw[n.a] = { self: hex(o, 0xa0) };
    if (d < 40 && inRoot < MAX_NODES) { const k = kids(o); if (k.length) n.kids = k.map((x) => walk(x, d + 1)); }
    return n;
  }
  // `label roots=0x..,0x..` adds roots found earlier (e.g. by a full
  // crawl): GAME_WINDOW is not reached through the top window's fields.
  const m = /\sroots=(\S+)/.exec(label);
  if (m) for (const x of m[1].split(',')) roots.set(ptr(x).toString(), ptr(x));
  if (!m && (!cachedRoots || cachedTop !== top.toString())) { cachedRoots = deepRoots(top); cachedTop = top.toString(); }
  if (!m) for (const r of cachedRoots) roots.set(r.toString(), r);
  // Visible roots first: run r60-40840's in-game dumps reached 19,487
  // nodes over 133 roots, and with the cap hit in hidden windows
  // (font_test, AFTERMATH, ...) GAME_WINDOW came out with no children and
  // no ENTITY_CARD [R].
  const shown = (r) => { try { const v = props(r).visible; return v === undefined || v === 1 || v === true || v === '1'; } catch (e) { return true; } };
  // `label only=NAME,NAME` walks just those roots (a dump of every loaded
  // window takes about a minute in game).
  const only = /\sonly=(\S+)/.exec(label);
  const want = only ? new Set(only[1].split(',').map((x) => x.toUpperCase())) : null;
  const rank = (r) => { const nm = (sstr(r.add(4)) || '').toUpperCase(); const i = FIRST.indexOf(nm); return i >= 0 ? i : FIRST.length + (shown(r) ? 0 : 1); };
  const ordered = [...roots.values()].filter((r) => !want || want.has((sstr(r.add(4)) || '').toUpperCase())).map((r, i) => [r, i, rank(r)]).sort((x, y) => x[2] - y[2] || x[1] - y[1]).map((x) => x[0]);
  const out = ordered.map((r) => { inRoot = 0; return walk(r, 0); });
  const f = new File(DIR + '/m2oracle-' + Process.id + '-gtree.jsonl', 'a');
  f.write(JSON.stringify({ label, now: Date.now(), top: cls(top), nodes, roots: out, raw }) + '\n'); f.close();
  return nodes;
}
const req = DIR + '/m2oracle-' + Process.id + '-gtreq.txt';
let seenReq = 0; const pending = [];
setInterval(() => {
  let t = ''; try { t = File.readAllText(req); } catch (e) { return; }
  const L = t.split(/\r?\n/).filter((x) => x);
  for (; seenReq < L.length; seenReq++) pending.push(L[seenReq]);
}, 300);
// Dumps run on the game's main thread (they call 0x77bff0): in its quant
// step, else in its message pump.
let busy = false;
function service() {
  if (busy || !pending.length) return;
  busy = true;
  const l = pending.shift();
  try { send({ gtree: l, nodes: dump(l) }); } catch (e) { send({ gtree_err: String(e) }); }
  busy = false;
}
try { Interceptor.attach(Process.getModuleByName('scene.dll').getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { service(); } }); } catch (e) {}
for (const nm of ['PeekMessageA', 'PeekMessageW', 'TranslateMessage']) { try { Interceptor.attach(Process.getModuleByName('user32.dll').getExportByName(nm), { onEnter() { service(); } }); } catch (e) {} }
send({ gtree_recorder: req });
