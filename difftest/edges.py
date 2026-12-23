#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Every kind of access at the ends of every region: one program, and a list of inputs for it.

  edges.py 0|3 out.so out.bin

The program reads from its input what it has to do, and at which address: a load or a store of
each size, with five different offsets, or a system call. The inputs name all addresses from 17
bytes before to 17 bytes behind the start and the end of each region. The regions are the
read-only data, the stack, the heap and eight pieces of input. Some of these pieces adjoin, some
have a gap behind them, some are read-only, one has one byte and one is empty. System calls get
these addresses for each of their pointers, with lengths from 0 to 33. For copies there are also
the distances at which the two pieces begin to overlap.
"""
import random
import struct
import sys

import programs

OFFSETS = (0, 1, -8, 32767, -32768)
LENGTHS = (0, 1, 4, 8, 16, 33)
VALUE = 0x8877665544332211
I = programs.INPUT
#        start, writable, length
REGIONS = [(I, 1, 200), (I + 200, 0, 45), (I + 245, 1, 1), (I + 246, 0, 8), (I + 254, 1, 0), (I + 255, 1, 64),
           (I + 319 + 10240, 1, 40), (I + 319 + 10240 + 40 + 3, 0, 40)]
HEAP_SIZE = 32768


class Probe(programs.Program):
    def __init__(self, v3):
        self.v3 = v3
        self.code, self.labels, self.fresh = [], {}, 0
        self.data, self.functions, self.table = bytes(range(33, 121)), 0, 88
        self.entry = self.label()
        self.here(self.entry)
        for r, off in ((6, 0), (7, 8), (8, 16), (9, 24), (5, 32)):
            self.load(r, 1, off, 8)
        self.ops = [(what, size, off) for size in (1, 2, 4, 8) for off in OFFSETS for what in ("load", "store", "imm")]
        self.ops += programs.SYSCALLS
        places = [self.label() for _ in self.ops]
        for n, to in enumerate(places):
            self.slot(0x15, 6, 0, 0, n, ("jump", to))
        self.slot(0x95)
        for op, to in zip(self.ops, places):
            self.here(to)
            if isinstance(op, tuple):
                what, size, off = op
                if what == "load":
                    self.load(0, 7, off, size)
                elif what == "store":
                    self.store(7, off, 9, size)
                else:
                    self.store_imm(7, off, 0x88776655, size)
            else:
                for r, s in ((1, 7), (2, 8), (3, 9), (4, 5)):
                    self.move(r, s)
                self.syscall(op)
            self.slot(0x95)


def points(p):
    """The start and end of every region, and some addresses that belong to none."""
    if p.v3:
        ro = [0, len(p.data)]
    else:  # up to the end of the last section that the loader maps, which is the read-only data
        ro = [programs.TEXT, programs.TEXT + p.elf().index(p.data) + len(p.data)]
    stack, heap = programs.STACK, programs.HEAP
    ends = ro + [stack, stack + programs.FRAME, stack + 64 * programs.FRAME, heap, heap + HEAP_SIZE]
    for start, _, n in REGIONS:
        ends += [start, start + n]
    return sorted(set(ends + [0, programs.TEXT, 5 << 32, 1 << 63, 1 << 64]))


def cases(p):
    """(operation, four numbers, the table of slices for sha256)."""
    near = sorted({(b + d) & programs.M64 for b in points(p) for d in range(-17, 18)})
    one, two, three = programs.HEAP + 1024, programs.HEAP + 4096, programs.HEAP + 8192
    text = I + 210
    for t in near:
        for op in p.ops:
            if isinstance(op, tuple):
                yield op, (t - op[2], 0, VALUE, 0), ()
        yield "sol_log_pubkey", (t, 0, 0, 0), ()
        yield "sol_memcmp_", (text, one, 8, t), ()
        yield "sol_memcmp_", (one, one + 8, 0, t), ()
        for count in (0, 1, 2):
            yield "sol_sha256", (t, count, one, 0), ()
            yield "sol_sha256", (I + 40, count, t, 0), ((text, 9), (one, 7))
        for n in LENGTHS:
            for op in ("sol_memcpy_", "sol_memmove_"):
                yield op, (t, text, n, 0), ()
                yield op, (one, t, n, 0), ()
                yield op, (t, t, n, 0), ()
            yield "sol_memset_", (t, VALUE, n, 0), ()
            yield "sol_memcmp_", (t, one, n, two), ()
            yield "sol_memcmp_", (text, t, n, two), ()
            yield "sol_log_", (t, n, 0, 0), ()
            yield "sol_panic_", (t, n, 7, 9), ()
            yield "sol_sha256", (I + 40, 2, three, 0), ((t, n), (text, 5))
            yield "sol_sha256", (I + 40, 2, three, 0), ((text, 5), (t, n))
    for n in (1, 2, 8, 33, 64, 300):
        for base in (one, I + 255, I + 200, I + 319 + 10240, programs.STACK + 5000):
            for d in sorted({s * k + e for s in (-1, 1) for k in (0, n) for e in range(-3, 4)}):
                for op in ("sol_memcpy_", "sol_memmove_"):
                    yield op, (base + d, base, n, 0), ()


def inputs(p):
    """The cases, one by one, as `agave-run exec` reads them."""
    rng, number = random.Random(1), {op: n for n, op in enumerate(p.ops)}
    body = bytes(rng.randrange(0x20, 0x7F) for _ in range(400))
    for op, args, slices in cases(p):
        first = struct.pack("<5Q", number[op], *(a & programs.M64 for a in args))
        first += b"".join(struct.pack("<QQ", a, n) for a, n in slices)
        regions, at = [], 0
        for k, (start, writable, n) in enumerate(REGIONS):
            b = body[at:at + n]
            at += n
            regions.append((start, writable, first + b[len(first):] if k == 0 else b))
        yield programs.case(100000, HEAP_SIZE, I + 40, regions)


def main():
    version, elf, out = sys.argv[1:]
    p = Probe(version == "3")
    open(elf, "wb").write(p.elf())
    with open(out, "wb") as f:
        f.writelines(inputs(p))


if __name__ == "__main__":
    main()
