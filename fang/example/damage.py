#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""damage.py FILE FOLDER [SEED] : larger changes to the code of a program than one byte. Writes one file for each kind into FOLDER, for
`check FILE --list FOLDER/KIND.txt ANSWERS THREADS`. Needs objdump.

  nop       each instruction, filled with nop
  swap      each two neighbouring instructions that are no jumps, exchanged
  register  each register in each instruction, replaced by each other one that fits into the same bytes
  number    each constant and each distance of 4 or 8 bytes in an instruction that is no jump: 24 other numbers
  jump      each jump and call: 32 other targets, which are starts of blocks, or instructions if the jump is a short one
  turn      each conditional jump, with the opposite condition
  skip      each memory check: its jump to the way for a refused address filled with nop; the whole check filled with nop; a jump over it
  limit     each memory check: each other limit that a check uses, together with an address that is up to 8 bytes higher or lower
  foreign   each block: the code of 8 other blocks of the three programs, cut off or filled up with nop

And whole programs: FOLDER/code-of-NAME.bin is FILE with the machine code of another program, and FOLDER/all-of-NAME.bin has the tables of
that program, too, so that only the sBPF program is the one of FILE. They are program files like FILE, for `check` without an option.

What is not drawn at random is complete. The same seed (1 if there is none) gives the same files."""
import os, random, re, struct, sys
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from kinds import disassemble, leads, program

GROUPS = {0x80, 0x81, 0x83, 0xc0, 0xc1, 0xc6, 0xc7, 0xd1, 0xd3, 0xf6, 0xf7, 0xff, 0x8f}  # the field `reg` is part of the opcode


def fields(b):
    """where the parts of an instruction are: rex, opcode, modrm, sib, distance, constant (place, size), or None"""
    f = dict(rex=None, vex=None, op=None, modrm=None, sib=None, far=None, value=None); i = 0
    while b[i] in (0x66, 0xf2, 0xf3): i += 1
    if b[i] == 0xc4: f["vex"] = i + 1; f["op"] = i + 3; i += 4; modrm = True
    else:
        if 0x40 <= b[i] < 0x50: f["rex"] = i; i += 1
        two = b[i] == 0x0f; i += two; f["op"] = i; o = b[i]; i += 1
        modrm = not (0xc8 <= o < 0xd0 or 0x80 <= o < 0x90) if two else not (0x50 <= o < 0x60 or 0x90 <= o < 0xc0 or o < 0x40 and o & 7 >= 4 or o in (0xc3, 0xcc, 0xe8, 0xe9, 0xeb, 0x68, 0x6a) or 0x70 <= o < 0x80)
    if modrm:
        f["modrm"] = i; m = b[i]; i += 1; mod = m >> 6
        if mod != 3 and m & 7 == 4: f["sib"] = i; base = b[i] & 7; i += 1
        else: base = m & 7
        n = 0 if mod == 3 else 1 if mod == 1 else 4 if mod == 2 or base == 5 else 0
        if n: f["far"] = (i, n); i += n
    if i < len(b): f["value"] = (i, len(b) - i)
    return f


def registers(b):
    """every version of the instruction in which one register is another one"""
    f = fields(b); m = f["modrm"]; out = []
    def bit(c, which, on):  # R, X and B are 4, 2 and 1 in a REX byte, and turned around in the highest bits of a VEX byte
        if f["vex"] is not None: k = which << 5; c[f["vex"]] = c[f["vex"]] & ~k | (0 if on else k); return True
        if f["rex"] is not None: c[f["rex"]] = c[f["rex"]] & ~which | (which if on else 0); return True
        return not on
    def put(at, shift, which, bad=()):
        for r in range(16):
            c = bytearray(b); c[at] = c[at] & ~(7 << shift) | (r & 7) << shift
            if r & 7 not in bad and bit(c, which, r >= 8) and c != b: out.append(bytes(c))
    if m is None:
        o = b[f["op"]]
        if 0x50 <= o < 0x60 or 0xb8 <= o < 0xc0 or f["op"] and b[f["op"] - 1] == 0x0f and o >= 0xc8: put(f["op"], 0, 1)
        return out
    if f["vex"] is not None or b[f["op"]] not in GROUPS or f["op"] and b[f["op"] - 1] == 0x0f: put(m, 3, 4)
    if b[m] >> 6 == 3: put(m, 0, 1)
    elif f["sib"] is None: put(m, 0, 1, (4, 5))
    else: put(f["sib"], 0, 1, (5,)); put(f["sib"], 3, 2, (4,))
    if f["vex"] is not None and b[f["vex"] + 1] & 0x78 != 0x78:
        for r in range(16):
            c = bytearray(b); c[f["vex"] + 1] = c[f["vex"] + 1] & 0x87 | (15 - r) << 3
            if c != b: out.append(bytes(c))
    return out


def parts(path):
    """the head, the code, and the ten lists behind it"""
    b = open(path, "rb").read(); size, = struct.unpack_from("<I", b, 48); at = 4096 + size; lists = []
    for width in (8, 1, 8, 8, 12, 8, 8, 8, 4, 20): n, = struct.unpack_from("<I", b, at); lists.append(b[at:at + 4 + width * n]); at += 4 + width * n
    return bytearray(b[:4096]), b[4096:4096 + size], lists


def whole(path, other, tables):
    """FILE with the code of another program, and with its tables if `tables` is true"""
    head, _, lists = parts(path); far, code, more = parts(other); head[48:52] = far[48:52]  # the size of the code
    if tables:
        head[24:32] = far[24:32]; head[40:48] = far[40:48]  # the distance; `first` and `heap_end`
        count = len(lists[8]) - 4; lists = lists[:3] + more[3:8] + [lists[8][:4] + more[8][4:4 + count].ljust(count, b"\0")] + more[9:]
    return bytes(head) + code + b"".join(lists)


def main():
    path, folder = sys.argv[1:3]; seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    here = os.path.dirname(os.path.abspath(path)); code, _, _, blocks = program(path); lines = list(disassemble(code, 64)); at = {a: i for i, (a, _, _) in enumerate(lines)}
    out = {k: [] for k in "nop swap register number jump turn skip limit foreign".split()}
    def add(kind, *pieces): out[kind].append(" ".join("%x:%s" % (a, bytes(b).hex()) for a, b in pieces))
    draw = lambda kind: random.Random("%s %d %s" % (os.path.basename(path), seed, kind))
    inside = [(a, b, t) for a, b, t in lines if t != "int3"]

    for a, b, t in inside:
        add("nop", (a, b"\x90" * len(b)))
        for c in registers(b): add("register", (a, c))

    for (a, b, t), (c, d, u) in zip(lines, lines[1:]):
        if not leads(t) and not leads(u) and b != d: add("swap", (a, d + b))

    r = draw("number"); numbers = []
    for a, b, t in inside:
        f = fields(b)
        if not leads(t): numbers += [(a + x[0], x[1], int.from_bytes(b[x[0]:sum(x)], "little")) for x in (f["far"], f["value"]) if x and x[1] >= 4]
    for a, n, x in numbers:
        found = set(); mask = (1 << 8 * n) - 1
        while len(found) < 24:
            y = [x + r.randint(-16, 16), x ^ 1 << r.randrange(8 * n), r.getrandbits(8 * n), r.choice(numbers)[2], x + r.choice((-1, 1)) * r.randrange(1 << 16)][r.randrange(5)] & mask
            if y != x: found.add(y)
        for y in sorted(found): add("number", (a, y.to_bytes(n, "little")))

    r = draw("jump"); starts = sorted({x for b in blocks for x in (b[1], b[3]) if x in at}); shared = sorted({leads(t)[1] for a, b, t in lines if leads(t) and leads(t)[1] is not None and leads(t)[1] < 0})
    for a, b, t in inside:
        w = leads(t)
        if not w or w[1] is None: continue
        n = 1 if b[0] == 0xeb or 0x70 <= b[0] < 0x80 else 4; end = a + len(b)
        there = [x for x in range(end - 128, end + 128) if x in at] if n == 1 else shared if w[1] < 0 else starts
        there = [x for x in there if x != w[1]]
        for x in sorted(r.sample(there, min(32, len(there)))): add("jump", (end - n, (x - end & (1 << 8 * n) - 1).to_bytes(n, "little")))
        if w[0] not in ("jmp", "call"): add("turn", (a, bytes([b[0] ^ 1]) if n == 1 else bytes([b[0], b[1] ^ 1])))

    limits = set(); checks = []
    for i, (a, b, t) in enumerate(lines):
        if not t.startswith("rorx r10,r11"): continue
        j = next((j for j in range(i, i + 9) if re.match(r"cmp r11,QWORD PTR \[rdi\+r10", lines[j][2])), None)
        if j is None or leads(lines[j + 1][2]) is None: continue
        limits.add(lines[j][1][-1]); checks.append((i, j))
    for i, j in checks:
        a, e = lines[i][0], lines[j + 1][0] + len(lines[j + 1][1]); jumps = [lines[k] for k in range(i, j + 2) if leads(lines[k][2])]
        for x, b, _ in jumps: add("skip", (x, b"\x90" * len(b)))
        if len(jumps) > 1: add("skip", *((x, b"\x90" * len(b)) for x, b, _ in jumps))
        add("skip", (a, b"\x90" * (e - a))); add("skip", (a, b"\xeb" + bytes([e - a - 2])))
        c, b, t = lines[i - 1]; f = fields(b); g = f["far"] if t.startswith("lea r11,") else None
        low = lines[j][0] + len(lines[j][1]) - 1
        for limit in sorted(limits):
            for d in range(-8, 9) if g else (0,):
                pieces = [(low, bytes([limit]))] if limit != code[low] else []
                if d:
                    x = int.from_bytes(b[g[0]:sum(g)], "little", signed=True) + d
                    if not -(1 << 8 * g[1] - 1) <= x < 1 << 8 * g[1] - 1: continue
                    pieces.append((c + g[0], (x & (1 << 8 * g[1]) - 1).to_bytes(g[1], "little")))
                if pieces: add("limit", *pieces)

    r = draw("foreign"); every = []
    for name in ("token.bin", "associated-token.bin", "memo.bin"):
        c, _, _, bs = program(os.path.join(here, name)); every += [c[x:y] for b in bs for x, y in (b[1:3], b[3:5]) if y > x]
    for b in blocks:
        for x, y in (b[1:3], b[3:5]):
            if y <= x: continue
            for _ in range(8):
                c = r.choice(every)[:y - x].ljust(y - x, b"\x90")
                if c != code[x:y]: add("foreign", (x, c))

    os.makedirs(folder, exist_ok=True)
    open(os.path.join(folder, "shared.bin"), "wb").write(open(os.path.join(here, "shared.bin"), "rb").read())
    for name in ("token.bin", "associated-token.bin", "memo.bin"):
        if name != os.path.basename(path):
            for tables, word in ((False, "code-of-"), (True, "all-of-")): open(os.path.join(folder, word + name), "wb").write(whole(path, os.path.join(here, name), tables))
    for k, x in out.items(): open(os.path.join(folder, k + ".txt"), "w").write("".join(l + "\n" for l in x)); print("%-9s %8d changes" % (k, len(x)))


main()
