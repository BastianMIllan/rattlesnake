#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""tables.py [FILE.jsonl ...] : the tables of this folder from the raw lines, by both clocks. Without a name: hour, earlier and cost, as in tables.txt

A round counts if every contestant has an undisturbed run in it. Medians are over the undisturbed runs of these rounds. A ratio is taken within a round; of the
ratios the table has the median, the smallest and the largest. Ratios are cut off, not rounded. A median time is rounded up, that of Agave is cut off."""
import json, math, statistics as st, sys
from pathlib import Path

cut = lambda x, n=2: '%.*f' % (n, math.floor(x * 10 ** n + 1e-9) / 10 ** n)
up = lambda x: '%.2f' % (math.ceil(x * 100 - 1e-9) / 100)
CLOCKS = {'to the last bank hash': 'ms', 'until the housekeeping is through': 'ms_until_all_is_cleaned'}


def tables(path):
    lines = [json.loads(l) for l in open(path)]
    names = list(dict.fromkeys(l['name'] for l in lines))
    print('== %s: %d runs, %d of them right' % (path.name, len(lines), sum(l['right'] for l in lines)))
    print('%5s  %-13s %12s %12s  %7s %7s %8s  %9s %9s  %s' % ('round', 'name', 'last hash, s', 'all done, s', 'half ms', '99 % ms', 'slowest', 'processor', 'memory', ''))
    for l in lines:
        r, b = l['result'], l['result']['ms_per_block']
        print('%5d  %-13s %12.3f %12.3f  %7.2f %7.2f %8.1f  %7.0f s %6d MB  %s%s' % (l['round'], l['name'], r['ms'] / 1e3, r['ms_until_all_is_cleaned'] / 1e3, b['half'], b['of_100'], b['worst'],
              r['processor_ms'] / 1e3, r['most_memory_mb'], '' if l['right'] else 'NOT RIGHT ', 'disturbed: ' + l['disturbed'] if l.get('disturbed') else ''))
    good = {}
    for l in lines:
        if not l.get('disturbed'):
            good.setdefault(l['round'], {})[l['name']] = l['result']
    good = {k: v for k, v in good.items() if len(v) == len(names)}
    print('rounds that count:', ', '.join(map(str, good)))
    if not good:
        return print()
    for title, clock in CLOCKS.items():
        print('\n%s' % title)
        middle = {n: st.median(v[n][clock] for v in good.values()) / 1e3 for n in names}
        order = sorted(names, key=lambda n: -middle[n])
        for n in order:
            print('  %-13s median %8s s' % (n, (cut if n == 'agave' else up)(middle[n])))
        for i, a in enumerate(order):
            for b in order[i + 1:]:
                q = [v[a][clock] / v[b][clock] for v in good.values()]
                print('  %-30s %s  (%s to %s)' % (a + ' / ' + b, cut(st.median(q), 3), cut(min(q), 3), cut(max(q), 3)))
    print('\nmedians of the other numbers')
    for n in names:
        v = [x[n] for x in good.values()]
        m = lambda f: st.median(f(x) for x in v)
        print('  %-13s half of the blocks %.2f ms, 99 of 100 %.2f ms, processor time %.0f s, most memory %.1f GB' % (
            n, m(lambda x: x['ms_per_block']['half']), m(lambda x: x['ms_per_block']['of_100']), m(lambda x: x['processor_ms']) / 1e3, m(lambda x: x['most_memory_mb']) / 1e3))
    print()


here = Path(__file__).resolve().parent
for p in map(Path, sys.argv[1:] or [here / (n + '.jsonl') for n in ('hour', 'earlier', 'cost')]):
    tables(p)
