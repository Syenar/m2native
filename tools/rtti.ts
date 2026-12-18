// Recover C++ classes, their base classes and vtables from MSVC RTTI in a
// 32-bit PE (Majesty2.exe ships without symbols for its game code).
//
//   bun tools/rtti.ts PATH/Majesty2.exe [CLASS-FILTER] > classes.json
//
// MSVC layout: a vtable is preceded by a pointer to its
// RTTICompleteObjectLocator {sig 0, offset, cdOffset, pTypeDescriptor,
// pClassHierarchyDescriptor}; the TypeDescriptor holds the decorated name
// (".?AVName@Ns@@") at +8; the hierarchy descriptor lists base classes.
// Reads the file only; prints JSON.

const [path, filter] = Bun.argv.slice(2);
if (!path) throw new Error("usage: bun tools/rtti.ts EXE [FILTER]");
const buf = new Uint8Array(await Bun.file(path).arrayBuffer());
const dv = new DataView(buf.buffer);
const u32 = (o: number) => dv.getUint32(o, true);

const pe = u32(0x3c);
const nsec = dv.getUint16(pe + 6, true);
const optSize = dv.getUint16(pe + 20, true);
const base = u32(pe + 52);
type Sec = { name: string; va: number; size: number; raw: number };
const secs: Sec[] = [];
for (let i = 0; i < nsec; i++) {
  const o = pe + 24 + optSize + 40 * i;
  const name = new TextDecoder().decode(buf.subarray(o, o + 8)).replace(/\0.*$/, "");
  secs.push({ name, va: base + u32(o + 12), size: u32(o + 16), raw: u32(o + 20) });
}
const off = (va: number) => {
  for (const s of secs) if (va >= s.va && va < s.va + s.size) return va - s.va + s.raw;
  return -1;
};
const text = secs.find((s) => s.name === ".text")!;
const inText = (va: number) => va >= text.va && va < text.va + text.size;
const cstr = (o: number) => {
  let e = o;
  while (e < buf.length && buf[e]) e++;
  return new TextDecoder("latin1").decode(buf.subarray(o, e));
};

const hex = (v: number) => "0x" + v.toString(16);
// Demangle ".?AVName@Inner@Outer@@" -> "Outer::Inner::Name".
const demangle = (m: string) => {
  const body = m.replace(/^\.\?A[VUW]/, "").replace(/@@$/, "");
  return body.split("@").reverse().join("::");
};

// Type descriptors: find every ".?AV" name and take the descriptor at -8.
const typeAt = new Map<number, string>();
for (let i = 8; i < buf.length - 4; i++) {
  if (buf[i] === 0x2e && buf[i + 1] === 0x3f && buf[i + 2] === 0x41 && (buf[i + 3] === 0x56 || buf[i + 3] === 0x55)) {
    const s = cstr(i);
    if (s.endsWith("@@")) {
      const sec = secs.find((x) => i >= x.raw && i < x.raw + x.size);
      if (sec) typeAt.set(i - 8 - sec.raw + sec.va, demangle(s));
    }
  }
}

// Names: exported functions, and `jmp [IAT]` thunks named by their import.
const names = new Map<number, string>();
const dir = (k: number) => ({ rva: u32(pe + 24 + 96 + 8 * k), size: u32(pe + 24 + 100 + 8 * k) });
{
  const e = dir(0);
  if (e.rva) {
    const eo = off(base + e.rva);
    const n = u32(eo + 24), funcs = off(base + u32(eo + 28)), nm = off(base + u32(eo + 32)), ords = off(base + u32(eo + 36));
    for (let k = 0; k < n; k++) {
      const ord = dv.getUint16(ords + 2 * k, true);
      names.set(base + u32(funcs + 4 * ord), cstr(off(base + u32(nm + 4 * k))));
    }
  }
  const imp = new Map<number, string>();
  const d = dir(1);
  if (d.rva) {
    for (let o = off(base + d.rva); u32(o + 12); o += 20) {
      const dll = cstr(off(base + u32(o + 12)));
      const ilt = off(base + (u32(o) || u32(o + 16)));
      for (let k = 0; ; k++) {
        const v = u32(ilt + 4 * k);
        if (!v) break;
        const nmv = v & 0x80000000 ? `#${v & 0xffff}` : cstr(off(base + v) + 2);
        imp.set(base + u32(o + 16) + 4 * k, `${dll}!${nmv}`);
      }
    }
  }
  const nameOf = (f: number) => {
    const o = off(f);
    if (o >= 0 && buf[o] === 0xff && buf[o + 1] === 0x25) return imp.get(u32(o + 2));
    return undefined;
  };
  for (let a = text.va; a < text.va + text.size; a += 1) {
    // Only thunks referenced from vtables matter; resolved lazily below.
    break;
  }
  (globalThis as any).nameOf = (f: number) => names.get(f) ?? nameOf(f);
}
const label = (f: number) => {
  const n = (globalThis as any).nameOf(f);
  return n ? `${hex(f)} ${n}` : hex(f);
};

type Cls = { name: string; bases: string[]; vtables: { va: string; offset: number; methods: string[] }[] };
const classes = new Map<string, Cls>();
const rdata = secs.find((s) => s.name === ".rdata")!;

const basesOf = (chd: number): string[] => {
  const o = off(chd);
  if (o < 0) return [];
  const n = u32(o + 8);
  const arr = off(u32(o + 12));
  if (arr < 0 || n > 64) return [];
  const out: string[] = [];
  for (let k = 1; k < n; k++) {
    const bcd = off(u32(arr + 4 * k));
    if (bcd < 0) continue;
    const t = typeAt.get(u32(bcd));
    if (t) out.push(t);
  }
  return out;
};

// Scan .rdata for "pointer to COL" followed by code pointers.
for (let o = rdata.raw; o < rdata.raw + rdata.size - 8; o += 4) {
  const col = u32(o);
  const co = off(col);
  if (co < 0 || u32(co) !== 0) continue;
  const name = typeAt.get(u32(co + 12));
  if (!name) continue;
  if (!inText(u32(o + 4))) continue;
  const methods: string[] = [];
  for (let p = o + 4; p < rdata.raw + rdata.size; p += 4) {
    const f = u32(p);
    if (!inText(f)) break;
    // Stop at the next vtable's COL pointer.
    const nco = off(u32(p));
    methods.push(label(f));
    if (methods.length > 400) break;
    void nco;
  }
  const va = o - rdata.raw + rdata.va + 4;
  let c = classes.get(name);
  if (!c) {
    c = { name, bases: basesOf(u32(co + 16)), vtables: [] };
    classes.set(name, c);
  }
  c.vtables.push({ va: hex(va), offset: u32(co + 4), methods });
}

const out = [...classes.values()]
  .filter((c) => !filter || c.name.toLowerCase().includes(filter.toLowerCase()))
  .sort((a, b) => a.name.localeCompare(b.name));
console.log(JSON.stringify(out, null, 1));
console.error(`${classes.size} classes with vtables, ${out.length} printed`);
