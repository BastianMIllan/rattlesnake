#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""make-steps.py SECONDS [--block=300] [--part=12] : the disturbances of a long run with four nodes, for STEPS of run.sh. Node 1 runs Fang, 0, 2 and 3 are unchanged. In every block of time:
- at its beginning one of the unchanged nodes starts anew with nothing but a snapshot that Fang's node has made (this keeps the disk small, too);
- then unchanged leaders are stopped for a moment in the middle of their blocks, 4 times, so that forks arise;
- in some blocks Fang's node stands still for 20 seconds, or is killed hard and comes back. In the first part it only stands still, so that one process of it runs all that time.
After PART blocks Fang's node starts anew with a snapshot of an unchanged node, and the unchanged ledger tool replays the ledger that it had."""
import sys
end = int(sys.argv[1])
option = lambda n, usual: next((int(a.split('=')[1]) for a in sys.argv if a.startswith('--%s=' % n)), usual)
block, part = option('block', 300), option('part', 12)
print('# seconds, step (make-steps.py %s)' % ' '.join(sys.argv[1:]))
for i, t in enumerate(range(0, end - 100, block)):
    if i and t < end - 250: print(t, 'fresh %d 1' % (0, 2, 3)[i % 3])
    if t + 130 < end - 150: print(t + block * 13 // 30, 'forks 0,2,3 4 --pause=12 --seed=%d' % t)
    s = t + block * 7 // 10
    if s > end - 250: continue
    if i % part == part - 1: print(s, 'fresh 1 %d' % (0, 2, 3)[i // part % 3])
    elif i % 3 == 2 if i < part else i % 4 == 1: print(s, 'pause 1 20')
    elif i > part and i % 4 == 3: print(s, 'kill 1'); print(s + 5, 'start 1')
