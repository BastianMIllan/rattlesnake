#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Whole generated programs, as ELF files, with inputs for them.

  programs.py 0|3 SEED INPUTS out.so out.bin

writes one program for sBPF version 0 or 3, and INPUTS cases for `agave-run exec` and
`runner exec`. `difftest gen` makes at most 14 instructions, with a small stack. Most of these
programs have 50 to 500 instructions, and a few have up to 40,000. They have up to ten functions
that call each other, directly and through pointers, up to the limit of 64 calls and over it. Each
call has its frame on a stack of 256 KiB. There are loops, branches and read-only data. A program
starts at any place in its code, and its system calls get pieces of memory of up to 12,000 bytes.
Most accesses hit their region. Some lie at its ends, and a few anywhere.
"""
import random
import struct
import sys

TEXT, STACK, HEAP, INPUT, FRAME = 1 << 32, 2 << 32, 3 << 32, 4 << 32, 4096
M64 = (1 << 64) - 1
ODD = [0, 1, 2, 7, 8, 15, 16, 31, 32, 33, 63, 64, 65, 0x7F, 0xFF, 0x7FFF, 0x8000, 0xFFFF, 0x7FFFFFFF, 0x80000000,
       0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFF8, 0xFFFF8000]
SIZES = {1: 0x10, 2: 0x08, 4: 0x00, 8: 0x18}
SYSCALLS = ["sol_log_", "sol_log_64_", "sol_log_compute_units_", "sol_log_pubkey", "sol_memcpy_", "sol_memmove_",
            "sol_memset_", "sol_memcmp_", "sol_sha256", "abort", "sol_panic_"]


def murmur3(data):
    h, n = 0, len(data)
    for i in range(0, n - n % 4, 4):
        k = int.from_bytes(data[i:i + 4], "little") * 0xCC9E2D51 & 0xFFFFFFFF
        k = (k << 15 | k >> 17) & 0xFFFFFFFF
        h ^= k * 0x1B873593 & 0xFFFFFFFF
        h = ((h << 13 | h >> 19) * 5 + 0xE6546B64) & 0xFFFFFFFF
    if n % 4:
        k = int.from_bytes(data[n - n % 4:], "little") * 0xCC9E2D51 & 0xFFFFFFFF
        k = (k << 15 | k >> 17) & 0xFFFFFFFF
        h ^= k * 0x1B873593 & 0xFFFFFFFF
    h ^= n
    h = (h ^ h >> 16) * 0x85EBCA6B & 0xFFFFFFFF
    h = (h ^ h >> 13) * 0xC2B2AE35 & 0xFFFFFFFF
    return h ^ h >> 16


KEYS = {name: murmur3(name.encode()) for name in SYSCALLS}


class Program:
    def __init__(self, rng, v3):
        self.rng, self.v3 = rng, v3
        self.code, self.labels, self.fresh = [], {}, 0
        # The input: up to six regions, some adjoining, some with a gap, some read-only or empty.
        self.input, at = [], INPUT
        for k in range(rng.choice([1, 2, 3, 4, 6])):
            size = rng.choice([0, 1, 8, 13, 96, 96, 165, 200, 1024, 4096, 10240, rng.randrange(400)])
            if k == 0:
                size = max(size, 96)
            self.input.append((at, k == 0 or rng.random() < 0.7, size))
            at += size + rng.choice([0, 0, 0, 1, 3, 8, 10240])
            if size == 0:
                at += 1  # no two regions start at the same address
        # Read-only data: ASCII text, text in UTF-8 with longer characters, random bytes, addresses of functions.
        text = bytes(rng.randrange(0x20, 0x7F) for _ in range(rng.choice([64, 600, 3000])))
        wide = "".join(rng.choice("aé€😀ñ") for _ in range(40)).encode()
        noise = rng.randbytes(rng.choice([8, 100, 1000]))
        self.ascii, self.wide = (0, len(text)), (len(text), len(wide))
        self.data = text + wide + noise
        self.data += bytes(-len(self.data) % 8)
        self.functions = rng.choice([1, 2, 3, 4, 6, 10])
        self.table = len(self.data)
        self.data += bytes(8 * self.functions)

    # ---- the assembler
    def slot(self, opc, dst=0, src=0, off=0, imm=0, fix=None):
        self.code.append((opc, dst, src, off, imm, fix))

    def label(self):
        self.fresh += 1
        return self.fresh

    def here(self, label):
        self.labels[label] = len(self.code)

    def lddw(self, r, v):
        """`v` is a number, ("fn", k) for the address of a function or ("ro", n) for one in the read-only data."""
        self.slot(0x18, r, 0, 0, v, "low")
        self.slot(0, 0, 0, 0, v, "high")

    def mov(self, r, v):
        if self.rng.random() < 0.6 and 0 <= v < 1 << 31:
            self.slot(0xB7, r, 0, 0, v)
        else:
            self.lddw(r, v & M64)

    def move(self, r, s):
        self.slot(0xBF, r, s)

    def add(self, r, v):
        self.slot(0x07, r, 0, 0, v)

    def load(self, r, base, off, size):
        self.slot(0x61 | SIZES[size], r, base, off)

    def store(self, base, off, r, size):
        self.slot(0x63 | SIZES[size], base, r, off)

    def store_imm(self, base, off, v, size):
        self.slot(0x62 | SIZES[size], base, 0, off, v)

    def syscall(self, name):
        if self.v3:
            self.slot(0x85, 0, 0, 0, KEYS[name])
        else:
            self.slot(0x85, 0, 0, 0, 0xFFFFFFFF, ("sys", name))

    # ---- choices
    def imm(self):
        return self.rng.choice(ODD) if self.rng.random() < 0.7 else self.rng.getrandbits(32)

    def reg(self):
        """A register to change: r8 and r9 count loops, so they are rarely chosen."""
        return self.rng.randrange(8) if self.rng.random() < 0.97 else self.rng.randrange(10)

    def areas(self):
        """The pieces of memory: name, start, whether it may be written, length."""
        ro = ("ro", None, False, len(self.data))
        out = [ro, ro, ("stack", STACK, True, 64 * FRAME), ("heap", HEAP, True, 32768), ("heap", HEAP, True, 32768)]
        return out + [("input", s, w, n) for s, w, n in self.input for _ in range(2)]

    def place(self, size, write, align=1):
        """An address for `size` bytes: in most cases inside of one region, sometimes at its ends, seldom anywhere."""
        rng = self.rng
        good = [a for a in self.areas() if a[3] >= size and (a[2] or not write)]
        what = rng.random()
        if what < 0.955 and good:
            name, start, _, n = rng.choice(good)
            off = rng.randrange(n - size + 1) if rng.random() < 0.8 else rng.choice([0, n - size])
            if rng.random() < 0.9:
                off -= ((start or 0) + off) % align if off >= align else off % align
        else:
            name, start, _, n = rng.choice(self.areas())
            off = rng.choice([0, n, n - size]) + rng.randrange(-9, 10) if what < 0.99 else \
                rng.getrandbits(rng.choice([16, 34, 64]))
        if name == "ro":
            return ("ro", off)
        return (start + off) & M64

    def length(self, most):
        rng = self.rng
        n = rng.choice([0, 1, 3, 7, 8, 9, 16, 31, 32, 33, rng.randrange(300), rng.randrange(300),
                        rng.randrange(2490, 2512), rng.randrange(2700, 2800), rng.randrange(12000)])
        return min(n, most) if rng.random() < 0.98 else rng.choice([M64, 1 << 63, (1 << 63) - 1, 1 << 32, 300000])

    # ---- pieces of a function
    def alu(self):
        rng = self.rng
        for _ in range(rng.randrange(1, 6)):
            op, wide, reg = rng.randrange(14), rng.random() < 0.6, rng.random() < 0.5
            d, s = self.reg(), rng.randrange(11)
            cls = 0x07 if wide else 0x04
            if op == 13:  # le, be
                self.slot(rng.choice([0xD4, 0xDC]), d, 0, 0, rng.choice([16, 32, 64]))
            elif op == 8:
                self.slot(0x80 | cls, d)
            elif op in (3, 9) and reg:
                if rng.random() < 0.95:  # no division by zero
                    self.move(5, s)
                    self.slot(0x47, 5, 0, 0, rng.choice([1, 2, 0x100, 0x7FFFFFFF]))
                    s = 5
                self.slot(op << 4 | cls | 8, d, s)
            elif reg:
                self.slot(op << 4 | cls | 8, d, s)
            else:
                v = self.imm()
                if op in (3, 9):
                    v = v or 3
                if op in (6, 7, 12):
                    v %= 64 if wide else 32
                self.slot(op << 4 | cls, d, 0, 0, v)

    def frame(self):
        """A load or store with r10 as its base: in the frame, in the caller's, or in that of the next call."""
        rng = self.rng
        size = rng.choice([1, 2, 4, 8, 8])
        k = rng.randrange(16 + size, FRAME + 1) if rng.random() < 0.5 else 16 + 8 * rng.randrange(1, 12)
        what = rng.random()
        off = -k if what < 0.93 else -FRAME - k if what < 0.97 else k if what < 0.985 else \
            rng.choice([0, -size, -FRAME, FRAME - size])
        which = rng.randrange(3)
        if which == 0:
            self.load(self.reg(), 10, off, size)
        elif which == 1:
            self.store(10, off, rng.randrange(11), size)
        else:
            self.store_imm(10, off, self.imm(), size)

    def pointer(self):
        """A load or store through an address that the program holds."""
        rng = self.rng
        size, write = rng.choice([1, 2, 4, 8]), rng.random() < 0.5
        at = self.place(size, write and rng.random() < 0.98)
        off = rng.choice([0, 0, 8, -8, rng.randrange(-32768, 32768)])
        p = rng.randrange(1, 8)
        self.lddw(p, at)
        if off:
            if off == -32768:
                off = -32767
            self.add(p, -off & 0xFFFFFFFF)
        if not write:
            self.load(self.reg(), p, off, size)
        elif rng.random() < 0.7:
            self.store(p, off, rng.randrange(11), size)
        else:
            self.store_imm(p, off, self.imm(), size)

    def index(self):
        """A load or store at a place that depends on a register."""
        rng = self.rng
        name, start, writable, n = rng.choice([a for a in self.areas() if a[3] >= 16])
        mask, size = (1 << (n - 8).bit_length() - 1) - 1, rng.choice([1, 2, 4, 8])
        i, p = rng.sample(range(1, 8), 2)
        self.move(i, rng.randrange(10))
        self.slot(0x57, i, 0, 0, mask)
        self.lddw(p, ("ro", 0) if name == "ro" else start)
        self.slot(0x0F, p, i)
        if writable and rng.random() < 0.5:
            self.store(p, 0, rng.randrange(11), size)
        else:
            self.load(self.reg(), p, 0, size)

    def mix(self):
        r = self.rng.randrange(10)
        self.slot(0xAF, 7, r)
        self.slot(0x27, 7, 0, 0, 0x01000193)

    def branch(self, depth):
        rng = self.rng
        other, end = self.label(), self.label()
        op, reg = rng.choice([1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13]), rng.random() < 0.5
        cls = 0x06 if self.v3 and rng.random() < 0.5 else 0x05
        self.slot(op << 4 | cls | (8 if reg else 0), rng.randrange(10), rng.randrange(11) if reg else 0, 0,
                  0 if reg else self.imm(), ("jump", other))
        self.blocks(depth + 1, rng.randrange(1, 4))
        if rng.random() < 0.5:
            self.slot(0x05, fix=("jump", end))
            self.here(other)
            self.blocks(depth + 1, rng.randrange(1, 3))
        else:
            self.here(other)
        self.here(end)

    def loop(self, depth):
        rng = self.rng
        r, top = 9 - self.loops, self.label()
        self.loops += 1
        self.mov(r, rng.choice([1, 2, 3, 5, 10, 40] if self.loops > 1 else [1, 3, 10, 50, 300]))
        self.here(top)
        self.blocks(depth + 1, rng.randrange(1, 4))
        self.add(r, 0xFFFFFFFF)
        self.slot(0x55, r, 0, 0, 0, ("jump", top))
        self.loops -= 1

    def call(self):
        rng = self.rng
        k = rng.randrange(self.functions)
        # r1 says how many calls may still follow. It was saved at r10 - 8.
        what = rng.random()
        if what < 0.45:
            self.mov(1, 0)
        else:
            self.load(1, 10, -8, 8)
            if what < 0.8:
                self.add(1, 0xFFFFFFFF)
            else:
                self.slot(0x77, 1, 0, 0, 1)
        for r in range(2, 6):
            if rng.random() < 0.3:
                self.move(r, rng.randrange(11))
        what = rng.random()
        if what < 0.6:
            self.slot(0x85, 0, 1, 0, 0, ("call", k))
            return
        r = rng.randrange(2, 8)
        if what < 0.8:
            self.lddw(r, ("fn", k))
        else:
            self.lddw(r, ("ro", self.table + 8 * k))
            self.load(r, r, 0, 8)
        if rng.random() < 0.02:
            self.add(r, rng.choice([1, 4, 7, 8, 0xFFFFFFF8, 0x7FFFFFF8]))
        self.callx(r)

    def callx(self, r):
        if self.v3:
            self.slot(0x8D, r)
        else:
            self.slot(0x8D, 0, 0, 0, r)

    def system(self):
        rng = self.rng
        name = rng.choice(SYSCALLS[:9] if rng.random() < 0.995 else SYSCALLS[9:])
        if name in ("sol_log_", "sol_panic_"):
            if rng.random() < 0.9:
                start, n = rng.choice([self.ascii, self.wide])
                off = rng.randrange(n + 1) if start == 0 else 0
                m = min(self.length(12000), n - off) if start == 0 else n
                self.lddw(1, ("ro", start + off))
            else:
                m = self.length(400)
                self.lddw(1, self.place(m if m < 400 else 0, False))
            self.mov(2, m)
        elif name == "sol_log_pubkey":
            self.lddw(1, self.place(32, False))
        elif name in ("sol_memcpy_", "sol_memmove_"):
            n = self.length(12000)
            m = n if n < 20000 else 0
            self.lddw(1, self.place(m, True))
            self.lddw(2, self.place(m, False))
            self.mov(3, n)
        elif name == "sol_memset_":
            n = self.length(12000)
            self.lddw(1, self.place(n if n < 20000 else 0, True))
            self.mov(2, self.imm())
            self.mov(3, n)
        elif name == "sol_memcmp_":
            n = self.length(12000)
            m = n if n < 20000 else 0
            a = self.place(m, False)
            self.lddw(1, a)
            self.lddw(2, a if rng.random() < 0.3 else self.place(m, False))
            self.mov(3, n)
            self.lddw(4, self.place(4, True, 4))
        elif name == "sol_sha256":
            count = rng.choice([0, 1, 1, 2, 3, 4])
            if rng.random() < 0.05:  # a table of zeros, or what was written to it, in the heap
                count = rng.choice([100, 1000, 2048, 20000, 20001])
                self.lddw(1, HEAP + 8 * rng.randrange(3))
            else:
                for k in range(count):
                    n = self.length(5000)
                    self.lddw(3, self.place(n if n < 20000 else 0, False))
                    self.store(10, -96 + 16 * k, 3, 8)
                    self.mov(3, n)
                    self.store(10, -88 + 16 * k, 3, 8)
                self.move(1, 10)
                self.add(1, -96 & 0xFFFFFFFF)
            self.mov(2, count)
            self.lddw(3, self.place(32, True))
        self.syscall(name)
        if rng.random() < 0.3:
            self.mix()

    def blocks(self, depth, n):
        rng = self.rng
        for _ in range(n):
            if len(self.code) > self.most:
                return
            what = rng.randrange(100)
            if what < 22:
                self.alu()
            elif what < 40:
                self.frame()
            elif what < 50:
                self.pointer()
            elif what < 60:
                self.index()
            elif what < 66:
                self.mix()
            elif what < 74 and depth < 4:
                self.branch(depth)
            elif what < 80 and depth < 4 and self.loops < 2:
                self.loop(depth)
            elif what < 90:
                self.call()
            elif what < 99:
                self.system()
            elif rng.random() < 0.5:
                self.slot(0x95)

    def function(self, k):
        rng = self.rng
        self.here(("fn", k))
        end = self.label()
        self.store(10, -8, 1, 8)
        self.slot(0x15, 1, 0, 0, 0, ("jump", end))
        self.loops = 0
        self.blocks(0, rng.randrange(2, 12))
        # A last call that carries the counter on, so that calls go deep.
        if rng.random() < 0.5:
            self.load(1, 10, -8, 8)
            self.add(1, 0xFFFFFFFF)
            self.slot(0x85, 0, 1, 0, 0, ("call", k if rng.random() < 0.7 else rng.randrange(self.functions)))
            self.mix()
        self.here(end)
        self.move(0, 7 if rng.random() < 0.7 else rng.randrange(10))
        if rng.random() < 0.985:
            self.slot(0x95)

    def make(self):
        rng = self.rng
        self.most = rng.choice([200, 600, 2000, 2000, 6000])
        order = list(range(self.functions))
        rng.shuffle(order)
        self.entry = self.label()
        first = rng.randrange(self.functions + 1)
        for n in range(self.functions + 1):
            if n == first:
                self.here(self.entry)
                for r in range(3, 10):
                    if rng.random() < 0.7:
                        self.lddw(r, rng.getrandbits(64) if rng.random() < 0.5 else self.place(8, False))
                self.mov(1, rng.choice([1, 2, 3, 5, 8, 20, 61, 62, 63, 64, 70]))
                self.slot(0x85, 0, 1, 0, 0, ("call", 0))
                self.slot(0xAF, 0, 6)
                self.slot(0x95)
            if n < self.functions:
                if rng.random() < 0.02:  # a long way to the next function
                    for _ in range(rng.choice([1000, 20000])):
                        self.slot(0x07, rng.randrange(10), 0, 0, 1)
                self.most += len(self.code) if n == 0 else 200
                self.function(order[n])

    # ---- the ELF file
    def resolve(self, text_at, data_at):
        """The slots, with every label and address filled in, and the system calls that a version 0 loader fills in."""
        def value(v):
            if isinstance(v, tuple):
                return text_at + 8 * self.labels[v] if v[0] == "fn" else (data_at + v[1]) & M64
            return v

        out, calls = bytearray(), []
        for n, (opc, dst, src, off, imm, fix) in enumerate(self.code):
            if fix == "low":
                imm = value(imm) & 0xFFFFFFFF
            elif fix == "high":
                imm = value(imm) >> 32
            elif fix is not None:
                kind, to = fix
                if kind == "jump":
                    off = self.labels[to] - n - 1
                elif kind == "call":
                    imm = (self.labels[("fn", to)] - n - 1) & 0xFFFFFFFF
                else:
                    calls.append((n, to))
            out += struct.pack("<BBhI", opc, dst | src << 4, off, imm & 0xFFFFFFFF)
        data = bytearray(self.data)
        for k in range(self.functions):
            struct.pack_into("<Q", data, self.table + 8 * k, text_at + 8 * self.labels[("fn", k)])
        return bytes(out), bytes(data), calls

    def elf(self):
        return self.elf3() if self.v3 else self.elf0()

    def elf3(self):
        text, data, _ = self.resolve(TEXT, 0)
        entry = TEXT + 8 * self.labels[self.entry]
        head = b"\x7fELF" + bytes([2, 1, 1, 0]) + bytes(8)
        head += struct.pack("<HHIQQQIHHHHHH", 3, 247, 1, entry, 64, 0, 3, 64, 56, 2, 64, 0, 0)
        at = 64 + 2 * 56
        head += struct.pack("<IIQQQQQQ", 1, 4, at, 0, 0, len(data), len(data), 8)
        head += struct.pack("<IIQQQQQQ", 1, 1, at + len(data), TEXT, TEXT, len(text), len(text), 8)
        return head + data + text

    def elf0(self):
        """Sections: text, read-only data, dynamic symbols, their names, relocations, the dynamic
        table, section names."""
        text_at = 64 + 56 * 1
        text_at += -text_at % 16
        n = 8 * len(self.code)
        data_at = text_at + n + (-(text_at + n)) % 16
        text, data, calls = self.resolve(TEXT + text_at, TEXT + data_at)
        names, symbols, index = bytearray(b"\0"), bytearray(24), {}
        relocations = bytearray()
        for slot, name in calls:
            if name not in index:
                index[name] = len(symbols) // 24
                symbols += struct.pack("<IBBHQQ", len(names), 0x10, 0, 0, 0, 0)
                names += name.encode() + b"\0"
            relocations += struct.pack("<QQ", text_at + 8 * slot, index[name] << 32 | 10)
        out = bytearray(64 + 56)
        out += bytes(text_at - len(out)) + text
        out += bytes(data_at - len(out)) + data
        sections = [("", 0, 0, 0, 0, 0, 0), (".text", 1, 6, text_at, len(text), 0, 0),
                    (".rodata", 1, 2, data_at, len(data), 0, 0)]

        def section(name, kind, body, link=0, entry=0):
            out.extend(bytes(-len(out) % 8))
            sections.append((name, kind, 2, len(out), len(body), link, entry))
            out.extend(body)
            return sections[-1][3]

        symbols_at = section(".dynsym", 11, symbols, 4, 24)
        names_at = section(".dynstr", 3, names)
        rel_at = section(".rel.dyn", 9, relocations, 3, 16)
        table = [(6, symbols_at), (11, 24), (5, names_at), (10, len(names))]
        if relocations:
            table = [(17, rel_at), (18, len(relocations)), (19, 16)] + table
        dynamic = b"".join(struct.pack("<QQ", k, v) for k, v in table + [(0, 0)])
        dynamic_at = section(".dynamic", 6, dynamic, 4, 16)
        heads = bytearray(b"\0")
        where = {}
        for name, *_ in sections[1:] + [(".shstrtab",)]:
            where[name] = len(heads)
            heads += name.encode() + b"\0"
        section(".shstrtab", 3, heads)
        out += bytes(-len(out) % 8)
        table_at = len(out)
        for name, kind, flags, at, size, link, entry in sections:
            out += struct.pack("<IIQQQQIIQQ", where.get(name, 0), kind, flags, at if name else 0, at, size, link, 0,
                               8 if name else 0, entry)
        head = b"\x7fELF" + bytes([2, 1, 1, 0]) + bytes(8)
        entry = text_at + 8 * self.labels[self.entry]
        head += struct.pack("<HHIQQQIHHHHHH", 3, 247, 1, entry, 64, table_at, 0, 64, 56, 1, 64,
                            len(sections), len(sections) - 1)
        head += struct.pack("<IIQQQQQQ", 2, 6, dynamic_at, dynamic_at, dynamic_at, len(dynamic), len(dynamic), 8)
        out[:len(head)] = head
        return bytes(out)

    # ---- its inputs
    def inputs(self, n):
        """Inputs as (heap, address of the instruction data, regions), with other bytes in each, and
        now and then other lengths."""
        rng, pool, out = self.rng, self.rng.randbytes(1 << 16), []
        for _ in range(n):
            regions = []
            for k, (start, writable, size) in enumerate(self.input):
                if rng.random() < 0.1:
                    room = (self.input[k + 1][0] if k + 1 < len(self.input) else start + size + 64) - start
                    size = max(0, min(size + rng.randrange(-9, 10), room))
                at = rng.randrange(len(pool) - size) if size < len(pool) else 0
                body = pool[at:at + size]
                if rng.random() < 0.2:
                    body = bytes(size)
                regions.append((start, writable if rng.random() < 0.95 else not writable, body))
            heap = rng.choice([32768] * 6 + [32768 + 8 * rng.randrange(1000), 65536, 262144])
            out.append((heap, INPUT + rng.randrange(96), regions))
        return out


def case(budget, heap, data_at, regions):
    return struct.pack("<QQQQ", budget, heap, data_at, len(regions)) + b"".join(
        struct.pack("<QQQ", start, writable, len(body)) + body for start, writable, body in regions)


def program(v3, seed):
    p = Program(random.Random(seed), v3)
    p.make()
    return p


def budgets(rng, used, n):
    """`n` budgets for a run that used this many units: small ones, some on the way, and those
    around the end."""
    out = []
    for _ in range(n):
        what = rng.random()
        if what < 0.3:
            out.append(rng.randrange(0, 80))
        elif what < 0.7:
            out.append(rng.randrange(used + 1))
        else:
            out.append(max(0, used + rng.choice([-2, -1, -1, 0, 0, 1])))
    return out


def main():
    version, seed, n, elf, cases = sys.argv[1:]
    p = program(version == "3", int(seed))
    open(elf, "wb").write(p.elf())
    with open(cases, "wb") as f:
        for i in p.inputs(int(n)):
            f.write(case(200000, *i))


if __name__ == "__main__":
    main()
