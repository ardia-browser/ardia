import bisect, collections, re, struct, sys
import pefile
from capstone import Cs, CS_ARCH_X86, CS_MODE_64
from capstone.x86 import X86_OP_MEM, X86_OP_IMM, X86_REG_RIP
pe = pefile.PE(sys.argv[1], fast_load=True)
pe.parse_data_directories([1, 13])
base = pe.OPTIONAL_HEADER.ImageBase
imports = {}
for table in ("DIRECTORY_ENTRY_IMPORT", "DIRECTORY_ENTRY_DELAY_IMPORT"):
    for lib in getattr(pe, table, []):
        for f in lib.imports:
            if f.name:
                imports[f.address - base] = f.name.decode()
section = {s.Name.rstrip(b"\0").decode(): s for s in pe.sections}
data = {name: (s.VirtualAddress, s.get_data()) for name, s in section.items()}
def at(rva, size):
    for start, blob in data.values():
        if start <= rva < start + len(blob):
            return blob[rva - start:rva - start + size]
    return b""
pd = data[".pdata"][1]
functions = {}
for i in range(0, len(pd) - 11, 12):
    start, end, unwind = struct.unpack_from("<III", pd, i)
    if start:
        functions[start] = (end, unwind)
starts = sorted(functions)
def piece(rva):
    i = bisect.bisect_right(starts, rva) - 1
    return (starts[i], functions[starts[i]][0], functions[starts[i]][1]) if i >= 0 and rva < functions[starts[i]][0] else None
def head(rva):
    p = piece(rva)
    while p:
        info = at(p[2], 4)
        if len(info) < 4 or not (info[0] >> 3) & 4:
            return p[0]
        count = (info[2] + 1) & ~1
        parent = struct.unpack("<I", at(p[2] + 4 + count * 2, 4))[0]
        p = piece(parent)
    return None
md = Cs(CS_ARCH_X86, CS_MODE_64)
md.detail = True
md.skipdata = True
def text(rva):
    raw = at(rva, 160)
    m = re.match(rb"[\x20-\x7e]{5,}", raw)
    if m:
        return m[0].decode()
    m = re.match(rb"(?:[\x20-\x7e]\0){4,}", raw)
    return "L" + m[0].decode("utf-16-le") if m else None
def describe(rva, depth=0):
    start = head(rva)
    if start is None:
        return print("  no function at", hex(rva))
    parts = [p for p in starts if start <= p < start + 0x6000 and head(p) == start]
    calls, strings, imported, before = [], [], [], None
    for part in parts:
        for ins in md.disasm(at(part, functions[part][0] - part), part):
            for op in getattr(ins, "operands", []) if ins.id else []:
                if op.type == X86_OP_MEM and op.mem.base == X86_REG_RIP:
                    t = ins.address + ins.size + op.mem.disp
                    if t in imports:
                        imported.append((hex(ins.address), imports[t]))
                    elif ins.mnemonic == "lea" and text(t):
                        strings.append(text(t)[:110])
                if op.type == X86_OP_IMM and ins.mnemonic in ("call", "jmp") and piece(op.imm):
                    calls.append(op.imm)
            if ins.address + ins.size == rva:
                before = f"{ins.mnemonic} {ins.op_str}"
    print("  " * depth + f"at {hex(rva)}: function {hex(start)}, the call before: {before}")
    print("  " * depth + "  imports:", imported[:24])
    print("  " * depth + "  strings:", strings[:24])
    return calls
for line in open(sys.argv[2]):
    line = line.strip()
    if line.startswith("#"):
        print("\nSTEP", line)
    elif line:
        calls = describe(int(line, 16))
        if calls:
            for t, _ in collections.Counter(calls).most_common(40):
                near = head(t)
                for part in [p for p in starts if near is not None and near <= p < near + 0x1000 and head(p) == near][:3]:
                    for ins in md.disasm(at(part, functions[part][0] - part), part):
                        for op in getattr(ins, "operands", []) if ins.id else []:
                            if op.type == X86_OP_MEM and op.mem.base == X86_REG_RIP:
                                s = ins.address + ins.size + op.mem.disp
                                if s in imports or (ins.mnemonic == "lea" and text(s)):
                                    print("      callee", hex(near), imports.get(s) or repr(text(s)[:90]))
