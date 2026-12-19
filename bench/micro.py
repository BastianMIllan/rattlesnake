#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Micro-benchmarks: one sBPF v0 loop per kind of instruction, as raw cases for `runner` and
`agave-run` (`len, prog, budget, regs[11], regions, functions`).

  micro.py DIR       writes DIR/NAME.bin for each loop

Each loop runs ITER times; the stack is a 32 KiB writable region at 2^33 with r10 at its top.
"""
import os
import struct
import sys

ITER = 2_000_000
STACK = 0x2_0000_0000


def insn(opc, dst=0, src=0, off=0, imm=0):
    return struct.pack("<BBhi", opc, dst | (src << 4), off, imm)


def loop(body):
    """r1 counts down from ITER; body runs each time; then exit."""
    n = len(body) + 2  # body, sub, jne
    prog = insn(0xb7, 1, imm=ITER)                     # mov64 r1, ITER
    prog += insn(0xb7, 6, imm=1) + insn(0xb7, 7, imm=3)  # r6 = 1, r7 = 3
    prog += b"".join(body)
    prog += insn(0x17, 1, imm=1)                       # sub64 r1, 1
    prog += insn(0x55, 1, off=-(n), imm=0)             # jne r1, 0, back to body
    prog += insn(0xb7, 0, imm=0) + insn(0x95)          # mov r0, 0; exit
    return prog


LOOPS = {
    # 64-bit arithmetic
    "alu": loop([insn(0x0f, 2, 6), insn(0xaf, 3, 2), insn(0x2f, 4, 7), insn(0x77, 4, imm=3)]),
    # loads and stores on the stack
    "mem": loop([insn(0x79, 2, 10, off=-8), insn(0x07, 2, imm=1), insn(0x7b, 10, 2, off=-8),
                 insn(0x61, 3, 10, off=-16)]),
    # taken and untaken branches
    "branch": loop([insn(0x15, 6, off=1, imm=0), insn(0x07, 2, imm=1), insn(0x2d, 6, 7, off=0),
                    insn(0x05, off=0)]),
    # 32-bit arithmetic and byte swaps
    "alu32": loop([insn(0x0c, 2, 6), insn(0xac, 3, 2), insn(0xdc, 3, imm=32), insn(0x34, 2, imm=3)]),
}


def case(prog):
    out = struct.pack("<Q", len(prog)) + prog + struct.pack("<Q", 100_000_000)
    regs = [0] * 11
    regs[10] = STACK + 4096
    out += struct.pack("<11Q", *regs)
    out += struct.pack("<Q", 5)
    out += struct.pack("<QQQ", 0, 0, 0)                                     # no read-only data
    out += struct.pack("<QQQ", 0x1_0000_0000, 0, len(prog)) + prog          # the program, read-only
    out += struct.pack("<QQQ", STACK, 1, 32768) + bytes(32768)              # the stack
    out += struct.pack("<QQQ", 0x3_0000_0000, 1, 0)                         # the heap
    out += struct.pack("<QQQ", 0x4_0000_0000, 1, 0)                         # the input
    out += struct.pack("<QQQ", 1, 1910755201, 0)                            # the entrypoint
    return out


d = sys.argv[1]
os.makedirs(d, exist_ok=True)
for name, prog in LOOPS.items():
    open(os.path.join(d, name + ".bin"), "wb").write(case(prog))
    print(name, len(prog) // 8, "instructions")
