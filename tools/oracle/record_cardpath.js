// Why the selected-object card (GAME_WINDOW / panel_sel_obj) does not
// show its production panel after exec.js `selbld` [R r78: panel_obj_ttx
// and panel_production visible 0]. Entry/exit hooks only; reads memory.
// The path [O, REA kai-decomp 0x625060, 0x623b10, 0x622fb0, 0x5b05a0,
// 0x5b0320, 0x5af2b0]: event 0x6ad0e2 -> the in-game interface handler
// 0x625060 -> (0x5747b0 false, 0x463ef0 false, item type != 0x100)
// 0x623b10(item, type, ...) -> when the item's entity (+0x10) differs from
// the window's +0xd4: type 4 -> 0x622fb0(entity, 1, a4, a5) ->
// 0x5b05a0(entity) on the controller [this+0x94] -> 0x5b0320 -> 0x5af2b0(show).
// 0x623b10 then calls 0x5d8690(item, type, 1) and 0x5d1220(entity) when
// the selection changed.
// Lines of <tmp>/m2oracle-<pid>-cardpath.jsonl: {ev, t, ...}.
const DIR = Process.getTmpDir();
const out = new File(DIR + '/m2oracle-' + Process.id + '-cardpath.jsonl', 'a');
const T0 = Date.now();
const log = (o) => { o.t = Date.now() - T0; out.write(JSON.stringify(o) + '\n'); out.flush(); };
const rd = (p, o, k) => { try { return k === 'u8' ? p.add(o).readU8() : p.add(o).readU32(); } catch (e) { return null; } };
const hex = (v) => (v === null ? null : '0x' + (v >>> 0).toString(16));
function att(a, cb) { try { Interceptor.attach(ptr(a), cb); } catch (e) { send({ cardpath_err: a.toString(16), e: String(e) }); } }
// 0x5747b0 / 0x463ef0: their return values while 0x625060 runs.
let inHandler = 0;
att(0x625060, { onEnter() { inHandler++; }, onLeave() { inHandler--; } });
for (const a of [0x5747b0, 0x463ef0]) {
  att(a, { onLeave(r) { if (inHandler) log({ ev: 'check', fn: a.toString(16), ret: r.toInt32() & 0xff }); } });
}
att(0x623b10, {
  onEnter(args) {
    const it = args[0], w = this.context.ecx;
    log({ ev: 'sel', item: [0, 4, 8, 0xc, 0x10].map((o) => hex(rd(it, o))), flag8: rd(it, 8, 'u8'), win: w.toString(), d0: hex(rd(w, 0xd0)), d4: hex(rd(w, 0xd4)), e0: hex(rd(w, 0xe0)), de: rd(w, 0xde, 'u8'), ctl94: hex(rd(w, 0x94)) });
  },
});
att(0x622fb0, { onEnter(args) { log({ ev: 'bldsel', ent: args[0].toString(), a2: args[1].toInt32(), a3: args[2].toInt32() & 0xff, a4: args[3].toInt32() & 0xff }); } });
att(0x5b05a0, { onEnter(args) { const c = this.context.ecx; log({ ev: 'setbld', ctl: c.toString(), ent: args[0].toString(), c_before: hex(rd(c, 0xc)) }); this.c = c; }, onLeave() { log({ ev: 'setbld_after', c: hex(rd(this.c, 0xc)), c1c: hex(rd(this.c, 0x1c)) }); } });
att(0x5af2b0, { onEnter(args) { log({ ev: 'prodvis', show: args[0].toInt32() & 0xff }); } });
att(0x5d8690, { onEnter(args) { log({ ev: 'card_5d8690', type: args[1].toInt32() }); } });
att(0x5d1220, { onEnter(args) { log({ ev: 'card_5d1220', ent: args[0].toString() }); } });
send({ cardpath_recorder: DIR + '/m2oracle-' + Process.id + '-cardpath.jsonl' });
