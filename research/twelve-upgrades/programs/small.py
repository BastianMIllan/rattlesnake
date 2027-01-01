# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# small.py TO : writes the three test programs that are only a few instructions long
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / 'tools')); sys.dont_write_bytecode = True
from lab import *
to = Path(sys.argv[1]); END = mov(0, 0) + EXIT
(to / 'noop_v3.so').write_bytes(elf(END))                                                                  # nothing
(to / 'modexp_v3.so').write_bytes(elf(mov(1, 0) + mov(2, 0) + call(murmur('sol_big_mod_exp')) + END))      # names a system call that only a later upgrade brings
t = mov(6, 3) + ins(0x67, 6, imm=32)
for r in range(1, 6): t += ins(0x7b, 6, r, 8 * (r - 1))                                                    # r1 to r5 as they are at the start: into the return data and the log
(to / 'show_v3.so').write_bytes(elf(t + ins(0xbf, 1, 6) + mov(2, 40) + call(murmur('sol_set_return_data')) + ins(0xbf, 1, 6) + mov(2, 40) + call(murmur('sol_log_')) + END))
