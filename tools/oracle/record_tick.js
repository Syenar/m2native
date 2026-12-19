// Record the game clock: [frame ms, quant ms, game-time advance, speed] per quant,
// sent in batches of 500 (crates/m2-sim/tests/oracle_tick.json was made with this).
const m = Process.getModuleByName('scene.dll');
const nq = m.getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
const dq = m.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z');
let rows = [], lastMs = null, batch = 0;
Interceptor.attach(dq, { onEnter() { lastMs = this.context.esp.add(4).readS32(); } });
Interceptor.attach(nq, {
  onEnter() { this.qc = this.context.ecx; this.t0 = this.qc.add(0x40).readU32(); this.q = this.qc.add(0x48).readS32(); this.sp = this.qc.add(0x44).readFloat(); },
  onLeave() { rows.push([lastMs, this.q, this.qc.add(0x40).readU32() - this.t0, +this.sp.toFixed(4)]);
    if (rows.length >= 500) { send({ tick_batch: batch++, rows }); rows = []; } }
});
