// Record where the synced generator is stepped inside a tree fall's
// physics start. A felled tree (0x65d850) makes three draws at 0x65d954,
// 0x65d96f and 0x65d98a, then calls xEntity::xPhysics::SimulationTry(e, 1,
// "FallDown") (scene.dll 0x10070650), then a fourth draw at 0x65da74 (REA
// decompile of Majesty2.exe 0x65d850). The game makes a varying number of
// draws inside SimulationTry (0, 50, 68, 117 seen in rnd-3120 and
// cs-18252) that no record_rng.js reader site was charged with; the port
// makes none.
//
// While SimulationTry runs (from 0x65d850 only), the thread is followed
// with Stalker: a callout at the start of every basic block reads the
// counter, and a change is charged to the block that ran before it. The
// block addresses are then looked up in REA to find the drawing code.
// The first MAX_FALLS falls are followed; after them only the counters
// around each fall are logged.
//
// Load with record_randomizer.js (which forces the mode on), after
// background.js and before startmission.js: the randomizer's moves fell
// trees on 05_exp_03. Only reads memory.
//
// Lines of <tmp>/m2oracle-<pid>-treefall.jsonl:
//   {ev:"fall", k, c, e}        0x65d850 entered (fall k, entity e)
//   {ev:"sim", k, c0, c1}       SimulationTry's counter in and out
//   {ev:"d", k, blk, n, c}      n steps after block blk (module:offset)
//   {ev:"blocks", k, list}      every distinct block the fall's
//                               SimulationTry ran, with its run count
//                               (only for followed falls; capped)
//   {ev:"fallout", k, c}        0x65d850 left
'use strict';
const MAX_FALLS = 12;
const MAX_BLOCKS = 4000;
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const out = new File(dir + '/m2oracle-' + Process.id + '-treefall.jsonl', 'w');
let buf = [];
const log = (o) => buf.push(JSON.stringify(o));
setInterval(() => { if (buf.length) { out.write(buf.join('\n') + '\n'); out.flush(); buf = []; } }, 500);
const synced = ptr(0x87d0d0).readPointer().add(0x550);
const counter = synced.add(4);
const cnt = () => counter.readU32();
const name = (p) => {
  const m = Process.findModuleByAddress(p);
  return m ? m.name + ':0x' + p.sub(m.base).add(m.name.toLowerCase().endsWith('.exe') ? 0x400000 : 0x10000000).toString(16) : p.toString();
};
let k = -1, inFall = false, following = false, tid = 0;
let lastC = 0, lastBlk = null, runs = null;
Interceptor.attach(ptr(0x65d850), {
  onEnter() { k++; inFall = true; log({ ev: 'fall', k, c: cnt(), e: this.context.ecx.toString() }); },
  onLeave() { inFall = false; log({ ev: 'fallout', k, c: cnt() }); },
});
const scene = Process.findModuleByName('scene.dll');
const simTry = scene.base.add(0x10070650 - 0x10000000);
Interceptor.attach(simTry, {
  onEnter() {
    if (!inFall) return;
    this.mine = true;
    this.c0 = cnt();
    if (k >= MAX_FALLS) return;
    following = true;
    tid = this.threadId;
    lastC = this.c0;
    lastBlk = 'entry';
    runs = new Map();
    Stalker.follow(tid, {
      transform(it) {
        let ins = it.next();
        const nm = name(ins.address);
        it.putCallout(() => {
          if (!following) return;
          const c = cnt();
          if (c !== lastC) { log({ ev: 'd', k, blk: lastBlk, n: (c - lastC) >>> 0, c }); lastC = c; }
          if (runs.size < MAX_BLOCKS || runs.has(nm)) runs.set(nm, (runs.get(nm) || 0) + 1);
          lastBlk = nm;
        });
        while (ins !== null) { it.keep(); ins = it.next(); }
      },
    });
  },
  onLeave() {
    if (!this.mine) return;
    const c1 = cnt();
    if (following) {
      following = false;
      if (c1 !== lastC) log({ ev: 'd', k, blk: lastBlk, n: (c1 - lastC) >>> 0, c: c1 });
      Stalker.unfollow(tid);
      Stalker.garbageCollect();
      const list = [];
      runs.forEach((v, a) => list.push([a, v]));
      log({ ev: 'blocks', k, list });
    }
    log({ ev: 'sim', k, c0: this.c0, c1 });
  },
});
send({ treefall: 'recording', simTry: simTry.toString() });
