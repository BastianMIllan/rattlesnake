# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# epcmp.py A.txt B.txt [N] : two outputs of epochs/, chain by chain. N: shows the first different line of up to N chains
import re, sys
def read(path):
    out, k = {}, None
    for l in open(path):
        if re.match(r'(env|move|run): ', l): k = l.strip(); out[k] = []
        elif k: out[k].append(l.rstrip())
    return out
a, b, n = read(sys.argv[1]), read(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 0
assert list(a) == list(b) and a
bad = [k for k in a if a[k] != b[k]]; lines = sum(map(len, a.values()))
print('%d of %d chains the same (%s lines)' % (len(a) - len(bad), len(a), format(lines, ',')) + ''.join('\n  different: ' + k for k in bad))
for k in bad[:n]:
    d = [(x, y) for x, y in zip(a[k], b[k]) if x != y] or [('%d lines' % len(a[k]), '%d lines' % len(b[k]))]; d = [x for x in d if ' hash ' not in x[0]] or d
    print(k); print('   A', d[0][0].strip()[:200]); print('   B', d[0][1].strip()[:200])
