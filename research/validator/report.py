#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""report.py LOG : what Fang's node says about itself (the last line "fang-report" of each of its starts), summed over the starts, in few lines."""
import collections, json, re, sys
runs, last = [], None
for line in open(sys.argv[1], errors='replace'):
    if line.startswith('== '):
        if last: runs.append(last)
        last = None
    elif 'fang-report {' in line:
        last = line[line.index('fang-report ') + 12:]
if last: runs.append(last)
def total(name, *path):
    s = 0
    for r in runs:
        x = json.loads(r)
        for p in path: x = x[p] if not isinstance(x, dict) or p in x else 0
        s += x
    return s
g = lambda *p: total('', *p)
units = [g('programs', 'units_' + k) for k in ('own', 'agave', 'interpreter')]
print(json.dumps({
    'starts': len(runs),
    'checker': {k: g('checker', k) for k in ('asked', 'accepted', 'refused')},
    'instructions': dict(zip(('own code', 'code of Agave\'s compiler', 'interpreter'), units)), 'own_percent': round(100 * units[0] / max(1, sum(units)), 1),
    'programs': g('programs', 'programs'), 'programs_dropped': g('programs', 'dropped'), 'steps_inside_own': g('programs', 'steps_inside_own', 0),
    'table': {n: g('table', 'cnt', i) for n, i in (('transactions on the short way', 40), ('left to Agave\'s way', 41), ('tables cleared', 42), ('values compared with the store', 43), ('table given up while running', 44), ('not handed on', 45), ('handed on to a child', 46))},
    'votes': {k: g('votes', k) for k in ('blocks', 'blocks_usual', 'changed', 'unknown', 'leader', 'hashed', 'hashed_usual', 'compared', 'other_version', 'unusual')},
    'certificates': {k: g('certificates', k) for k in ('asked', 'in_group_here', 'alone_here', 'not_right', 'too_little_stake', 'right_after_all')},
}, indent=1))
