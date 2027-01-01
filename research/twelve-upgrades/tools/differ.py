# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# differ.py WINDOW A B [OUT] : compares two records of a window, every result and every state hash. OUT gets a line for each different transaction: number, what is different, its name
# differ.py A B BLOCKS        : the same for a recorded window, which has no names
#
# A record has 96 bytes for each block (the state hash first) and 72 for each transaction, as in research/one-hour/data/FORMAT.md
import collections, struct, sys
from pathlib import Path
from kinds import end, names
FIELDS = [('result', 0, 16), ('fee', 16, 24), ('balance of the payer', 24, 32), ('units', 32, 36), ('flags', 36, 40), ('logs', 40, 48), ('inner instructions', 48, 56), ('return data', 56, 64), ('loaded addresses', 64, 72)]
if sys.argv[3].isdigit(): what, files, out = None, sys.argv[1:3], None
else: what, files, out = names(sys.argv[1]), sys.argv[2:4], sys.argv[4] if len(sys.argv) > 4 else None
a, b = (Path(f).read_bytes() for f in files); at = len(a) - 72 * len(what) if what else 96 * int(sys.argv[3]); n = (len(a) - at) // 72
assert len(a) == len(b) and at > 0 and at % 96 == 0 and (len(a) - at) % 72 == 0
lines = []
for i in range(n) if a != b else ():
    x, y = (r[at + 72 * i:at + 72 * i + 72] for r in (a, b))
    if x == y: continue
    d = [name for name, s, e in FIELDS if x[s:e] != y[s:e]]
    text = end(x) + ' -> ' + end(y) if 'result' in d else 'units %+d' % (struct.unpack_from('<I', y, 32)[0] - struct.unpack_from('<I', x, 32)[0]) if 'units' in d and not {'fee', 'balance of the payer'} & set(d) else 'only ' + ' and '.join(d)
    lines.append('%d\t%s\t%s\n' % (i, text, what[i] if what else ''))
if out: Path(out).write_text(''.join(lines))
h = sum(a[96 * k:96 * k + 32] == b[96 * k:96 * k + 32] for k in range(at // 96))
print('results %d of %d the same, state hashes %d of %d%s' % (n - len(lines), n, h, at // 96, ', byte for byte' if a == b else ''))
if not out:
    for l in lines[:40]: print('  ' + l.rstrip())
