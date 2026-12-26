# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""fib.py N FILE: writes a Solana program that logs the first N Fibonacci numbers with sol_log_64_"""
import pathlib, sys
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "difftest"))
from programs import Program
p = Program.__new__(Program)
p.rng, p.v3, p.code, p.labels, p.fresh, p.data, p.functions, p.table, p.entry = None, False, [], {"entry": 0}, 0, b"numbers\0", 0, 0, "entry"
imm = lambda r, v: p.slot(0xB7, r, 0, 0, v)
reg = lambda r, s: p.slot(0xBF, r, s)
for r in (2, 3, 4, 5):
    imm(r, 0)
imm(6, 0)                                    # a
imm(7, 1)                                    # b
imm(8, int(sys.argv[1]))                                  # how many
p.here("loop")
reg(1, 6)
p.syscall("sol_log_64_")
reg(9, 6)
reg(6, 7)
p.slot(0x0F, 7, 9)                           # a, b = b, a + b
p.slot(0x07, 8, 0, 0, -1)
p.slot(0x55, 8, 0, 0, 0, ("jump", "loop"))   # until all are logged
imm(0, 0)
p.slot(0x95)
open(sys.argv[2], "wb").write(p.elf0())
print(len(p.code), "instructions,", len(p.elf0()), "bytes")
