// record_behaviour.js — DRAFT, not run. Frida script; reads memory only.
// Writes <tmp>/m2oracle-<pid>-behaviour.jsonl. Floats are logged as u32 bits.
// See docs/gameplay.md section 8.1 for the hooks and the predicted values.
'use strict';

const mod = Process.getModuleByName('Majesty2.exe');
const va = (a) => mod.base.add(a - 0x400000);

function tempDir() {
  const getTempPathA = new NativeFunction(
    Module.getExportByName('kernel32.dll', 'GetTempPathA'), 'uint32', ['uint32', 'pointer']);
  const buf = Memory.alloc(520);
  const n = getTempPathA(520, buf);
  return buf.readAnsiString(n);
}

const out = new File(tempDir() + 'm2oracle-' + Process.id + '-behaviour.jsonl', 'a');
function log(obj) {
  out.write(JSON.stringify(obj) + '\n');
  out.flush();
}

const u32 = (p, off) => p.add(off).readU32();
const u8 = (p, off) => p.add(off).readU8();
const now = () => va(0x87d090).readPointer().readU32();
function lcg() {
  const r = va(0x87d0d0).readPointer().readPointer();
  return { st: r.readU32(), ctr: r.add(4).readU32() };
}
const ptrOf = (p) => p.toString();

// H1: first quant, before the first-deadline draw.
Interceptor.attach(va(0x4b6aac), {
  onEnter() {
    const b = this.context.esi;
    log(Object.assign({ ev: 'first', b: ptrOf(b), now: now(), ns: u32(b, 0x60), cs: u32(b, 0x64),
      period: va(0xabed1c).readU32() }, lcg()));
  },
});

// H2: the secs argument of the timer set.
Interceptor.attach(va(0x4b6b13), {
  onEnter() {
    log({ ev: 'first_secs', b: ptrOf(this.context.esi), secs: this.context.esp.readU32() });
  },
});

// H3: cadence draw (gate already passed).
Interceptor.attach(va(0x4b68c5), {
  onEnter() {
    const b = this.context.esi;
    log(Object.assign({ ev: 'cadence', b: ptrOf(b), now: now(), deadline: u32(b, 0x44), force: u8(b, 0x31),
      freq: va(0xabed4c).readU32(), fix1: va(0xabee0c).readU8() }, lcg()));
  },
});

// H4: update start.
Interceptor.attach(va(0x4b6780), {
  onEnter() {
    log(Object.assign({ ev: 'update', b: ptrOf(this.context.ecx), now: now() }, lcg()));
  },
});

// H5: everyday ask jitter draw.
Interceptor.attach(va(0x4b63fe), {
  onEnter() {
    const b = this.context.esi;
    log(Object.assign({ ev: 'ask', b: ptrOf(b), now: now(), elixir: u32(b, 0x48), exit: u32(b, 0x4c),
      askd: u32(b, 0x50), safety: u8(b, 0x34), stimer: u32(b, 0x40), ask: va(0xabedac).readU32() }, lcg()));
  },
});

// H6: hero crazy check (draw follows at 0x4e64c8).
Interceptor.attach(va(0x4e64b2), {
  onEnter() {
    const b = this.context.ecx;
    log(Object.assign({ ev: 'crazy', b: ptrOf(b), crazy: u32(b, 0x230) }, lcg()));
  },
});

// H7: building SOS draw.
Interceptor.attach(va(0x4b6e6b), {
  onEnter() {
    const unit = this.context.edi;
    log(Object.assign({ ev: 'sos', unit: ptrOf(unit), sos: u32(unit, 0x24) }, lcg()));
  },
});

// H8: Motivator count, before and after.
function motivator(m) {
  return {
    cur: u32(m, 0x18), max: [u32(m, 0x20), u32(m, 0x24)], cnt: [u32(m, 0x28), u32(m, 0x2c)],
    val: [u32(m, 0x34), u32(m, 0x48)], refresh: [u8(m, 0x58), u8(m, 0x59)], factor: [u32(m, 0x5c), u32(m, 0x60)],
  };
}
Interceptor.attach(va(0x4f1320), {
  onEnter() {
    this.m = this.context.ecx;
    log(Object.assign({ ev: 'count', m: ptrOf(this.m), now: now() }, motivator(this.m)));
  },
  onLeave() {
    log(Object.assign({ ev: 'count_after', m: ptrOf(this.m) }, motivator(this.m)));
  },
});

// H9: enter safety mode.
Interceptor.attach(va(0x4b6290), {
  onEnter() {
    this.b = this.context.ecx;
    log({ ev: 'enter_safety', b: ptrOf(this.b), now: now(), safety: u8(this.b, 0x34), locked: u8(this.b, 0x35),
      cs: u32(this.b, 0x64), timer: va(0xabeddc).readU32() });
  },
  onLeave() {
    log({ ev: 'enter_safety_after', b: ptrOf(this.b), safety: u8(this.b, 0x34), stimer: u32(this.b, 0x40) });
  },
});
