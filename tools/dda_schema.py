"""Extract the data fields of every game component from Majesty2.exe.

Components derive from xDda::eServer; their DDA_Handle (vtable slot 2) calls
xDda::Param(name, type_info, ...) once per field, usually through a small
typed wrapper. This script finds those wrappers (functions that push an RTTI
type descriptor and call xDda::Param), then walks each class's DDA_Handle and
records the string pushed before each wrapper call.

    bun tools/rtti.ts Majesty2.exe > classes.json
    python tools/dda_schema.py Majesty2.exe classes.json > schema.json

Static and heuristic: a field name built at run time is missed, and calls
into helper functions are listed as `calls` for manual follow-up.
"""
import json
import struct
import sys

import capstone

exe, classes_json = sys.argv[1], sys.argv[2]
d = open(exe, "rb").read()
pe = struct.unpack_from("<I", d, 0x3C)[0]
nsec = struct.unpack_from("<H", d, pe + 6)[0]
opt = struct.unpack_from("<H", d, pe + 20)[0]
base = struct.unpack_from("<I", d, pe + 52)[0]
secs = []
for i in range(nsec):
    o = pe + 24 + opt + 40 * i
    vs, va, rs, ra = struct.unpack_from("<4I", d, o + 8)
    secs.append((d[o:o + 8].rstrip(b"\0").decode(), base + va, max(vs, rs), ra, rs))


def off(va):
    for _, v, size, raw, rs in secs:
        if v <= va < v + rs:
            return va - v + raw
    return -1


def cstr(va):
    o = off(va)
    if o < 0:
        return None
    e = d.find(b"\0", o, o + 128)
    if e <= o:
        return None
    s = d[o:e]
    if all(32 <= c < 127 for c in s):
        return s.decode()
    return None


# Imports: IAT address -> name.
imports = {}
irva = struct.unpack_from("<I", d, pe + 24 + 104)[0]
o = off(base + irva)
while struct.unpack_from("<I", d, o + 12)[0]:
    dll = cstr(base + struct.unpack_from("<I", d, o + 12)[0])
    ilt = off(base + (struct.unpack_from("<I", d, o)[0] or struct.unpack_from("<I", d, o + 16)[0]))
    iat = base + struct.unpack_from("<I", d, o + 16)[0]
    k = 0
    while True:
        v = struct.unpack_from("<I", d, ilt + 4 * k)[0]
        if not v:
            break
        if not v & 0x80000000:
            imports[iat + 4 * k] = cstr(base + v + 2)
        k += 1
    o += 20

md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
text = next(s for s in secs if s[0] == ".text")


def disasm(va, limit=6000):
    o = off(va)
    out = []
    for ins in md.disasm(d[o:o + limit], va):
        out.append(ins)
        if ins.mnemonic == "ret" or ins.mnemonic == "int3":
            break
    return out


def call_target(ins):
    """Resolve `call imm`, `call [iat]` and `call thunk` (jmp [iat])."""
    if ins.mnemonic != "call":
        return None, None
    op = ins.op_str
    if op.startswith("dword ptr [0x"):
        a = int(op[len("dword ptr ["):-1], 16)
        return None, imports.get(a)
    try:
        t = int(op, 16)
    except ValueError:
        return None, None
    to = off(t)
    if to >= 0 and d[to] == 0xFF and d[to + 1] == 0x25:
        return t, imports.get(struct.unpack_from("<I", d, to + 2)[0])
    return t, None


PARAM = "?Param@xDda@@YAXPBDABVtype_info@@ABVeValueInfo@1@@Z"
type_names = {}
for i in range(0, len(d) - 4):
    pass
# Type descriptor names: ".?AV...@@" at descriptor+8.
import re

for m in re.finditer(rb"\.\?A[VUW][A-Za-z0-9_@?$]+@@|\.[HMNKJIFDE_]\x00", d):
    pass


def type_at(va):
    s = cstr(va + 8)
    if s and s.startswith(".?A"):
        return "::".join(reversed(s[4:-2].split("@")))
    if s and s.startswith("."):
        return {".H": "int", ".M": "float", ".N": "double", ".I": "uint", ".K": "ulong",
                ".J": "long", ".F": "short", ".D": "char", ".E": "uchar", "._N": "bool"}.get(s, s)
    return None


wrapper_cache = {}


def wrapper_type(fn):
    """If fn calls xDda::Param, return the type it registers (or '?')."""
    if fn in wrapper_cache:
        return wrapper_cache[fn]
    wrapper_cache[fn] = None
    ins = disasm(fn, 400)
    ty = None
    for k, i in enumerate(ins):
        if i.mnemonic == "push" and i.op_str.startswith("0x"):
            t = type_at(int(i.op_str, 16))
            if t:
                ty = t
        _, name = call_target(i)
        if name and "Param@xDda" in name:
            wrapper_cache[fn] = ty or "?"
            break
    return wrapper_cache[fn]


def walk(fn, depth=0, seen=None):
    """Fields registered by the handler at fn, following helper calls that
    themselves register fields. Groups (SublevelBegin/End) nest with '/'."""
    seen = seen if seen is not None else set()
    if fn in seen or depth > 3:
        return [], []
    seen.add(fn)
    fields, calls, group = [], [], []
    last_str, last_type = None, None
    regs = {}  # register -> import name loaded from the IAT
    for i in disasm(fn):
        if i.mnemonic == "mov" and ", dword ptr [0x" in i.op_str:
            r, m = i.op_str.split(", dword ptr [")
            regs[r] = imports.get(int(m[:-1], 16))
        if i.mnemonic == "call" and i.op_str in regs and regs[i.op_str]:
            t, name = None, regs[i.op_str]
        else:
            t, name = call_target(i)
        if i.mnemonic in ("push", "mov") and "0x" in i.op_str:
            imm = i.op_str.split(", ")[-1]
            if imm.startswith("0x"):
                v = int(imm, 16)
                st = cstr(v)
                if st:
                    last_str = st
                ty = type_at(v)
                if ty:
                    last_type = ty
        if t is None and name is None:
            continue
        prefix = "/".join(group + [""]) if group else ""
        if name and "SublevelBegin@xDda" in name:
            group.append(last_str or "?")
            last_str = None
            continue
        if name and "SublevelEnd@xDda" in name:
            if group:
                group.pop()
            continue
        if name and "Param@xDda" in name:
            fields.append({"name": prefix + (last_str or "<computed>"), "type": last_type or "?"})
            last_str, last_type = None, None
            continue
        if t is not None and text[1] <= t < text[1] + text[4]:
            ty = wrapper_type(t)
            if ty:
                fields.append({"name": prefix + (last_str or "<computed>"), "type": ty})
                last_str = None
                continue
            sub, subcalls = walk(t, depth + 1, seen)
            if sub:
                fields += [{"name": prefix + f["name"], "type": f["type"]} for f in sub]
            else:
                calls.append(hex(t))
    return fields, calls


classes = json.load(open(classes_json, encoding="utf-8"))
out = []
for c in classes:
    if "xDda::eServer" not in c["bases"]:
        continue
    vt = next((v for v in c["vtables"] if v["offset"] == 0), None)
    if not vt or len(vt["methods"]) < 3:
        continue
    slot = vt["methods"][2].split()
    if len(slot) > 1:  # inherited (named import)
        continue
    fn = int(slot[0], 16)
    fields, calls = walk(fn)
    out.append({"class": c["name"], "bases": c["bases"][:2], "dda_handle": hex(fn), "fields": fields, "unresolved_calls": calls[:12]})

json.dump(out, sys.stdout, indent=1)
print(f"{len(out)} classes, {sum(len(x['fields']) for x in out)} fields", file=sys.stderr)
