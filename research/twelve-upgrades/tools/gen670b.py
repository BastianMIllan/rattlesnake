# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# gen670b.py FRAME TO OLD.so NEW.so CALLEE.so : a window for the price of SIMD-0670: one program hands 1 to 64 accounts to another one, with the old call and with the new one
# More than 32 accounts need a transaction of the new kind (version 1, SIMD-0385)
import sys
from pathlib import Path
import lab
from lab import *
frame, to = Path(sys.argv[1]), Path(sys.argv[2]); start(670); me = wallet()
old, new, fixed, callee = (old_program(Path(p).read_bytes(), me) for p in sys.argv[3:7])
lab.transaction, blocks = version1, [[] for _ in range(6)]
for n in [0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 60]:
    for what, p in (('old', old), ('new', new), ('fixed', fixed)):
        w = wallet(); some = [fresh('account') for _ in range(n)]
        for k in some: put(k, SYSTEM, b'', 10**9)
        blocks[0].append(('%s %d' % (what, n), w, [(p, [(callee, 0)] + [(k, i % 2) for i, k in enumerate(some)], b'')]))
blocks = [b for b in blocks if b]
print(write(frame, to, blocks), 'transactions')
