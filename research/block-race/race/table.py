#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""table.py FILE.jsonl [FILE.jsonl ...] [base=agave] [only=NAME,..] [from=SLOT] [to=SLOT] [json=FILE] [skip=ROUND,..] : result of a race for the slots FROM..TO (default: all)
For every contestant: milliseconds (median over the rounds of the sum over the slots) and "times as fast as BASE":
  rounds  median of the ratios within the rounds, 95 % bootstrap interval over the rounds: how well this machine repeats it
  slots   ratio of the sums, slots as medians over the rounds, 95 % interval from drawing turns of four slots: how much it depends on the blocks
Clocks: tx (signatures, loading, execution, commit), nosig (without signatures), vm (inside programs).
The race itself:  race/table.py results/main.jsonl from=484198511
Several files: the rounds of every file are rounds of their own, and only= names the contestants that count (or their labels in the lines). So two series become one table:
  race/table.py results/after-the-race/parrot.jsonl results/after-the-race/parrot-and-its-jit.jsonl only=agave,agave-parrot from=484198511
skip= leaves rounds out of the figures and says so. A wrong run in them still counts as wrong."""
import sys, json, random, statistics as st
from names import long
opt = dict(a.split('=', 1) for a in sys.argv[1:] if '=' in a); files = [a for a in sys.argv[1:] if '=' not in a]
if not files: sys.exit(__doc__)
rows = [dict(json.loads(l), file=i) for i, f in enumerate(files) for l in open(f)]; only = {x for x in opt.get('only', '').split(',') if x}
for x in only - {y for r in rows for y in (r['spec'], long(r['spec']))}: sys.exit('no lines of ' + x)
if only: rows = [r for r in rows if only & {r['spec'], long(r['spec'])}]
names = list(dict.fromkeys(r['spec'] for r in rows))
lo, hi = int(opt.get('from', 0)), int(opt.get('to', 1 << 60)); base = opt.get('base', 'agave'); base = next((n for n in names if n == base or long(n) == base or n in ('STOCKv',) and base == 'agave'), base)
skip = {int(x) for x in opt.get('skip', '').split(',') if x}
K = ('tx', 'nosig', 'vm'); by = {}; broken = {}
for r in rows: # a run that ended without a result: said here and in the json; a contestant without any result has no numbers
    if not r.get('slots'): broken.setdefault(r['spec'], []).append([r['round'], str(r.get('err'))[:300]])
rows = [r for r in rows if r.get('slots')]; names = list(dict.fromkeys(r['spec'] for r in rows))
for n, v in broken.items(): print('NO RESULT: %s in %d runs, rounds %s: %s' % (long(n), len(v), [x[0] for x in v], v[0][1]))
if base not in names: sys.exit('no lines of ' + base)
for i, r in enumerate(rows):
    if r['round'] in skip: continue
    r['cut'] = {s['slot']: s for s in r['slots'] if lo <= s['slot'] <= hi}
    r['sum'] = {k: sum(s[k] for s in r['cut'].values()) for k in K}
    by.setdefault((r['file'], r['round']), {})[r['spec']] = r
full = [by[k] for k in sorted(by) if len(by[k]) == len(names)]
if not full: sys.exit('no complete round')
gone = sorted(skip & {r['round'] for r in rows})
if gone: print('left out by skip=: rounds', *gone)
wrong = {n: sum(r['spec'] == n and not r['match'] for r in rows) for n in names} # in all rounds, also in those that are left out
if base in broken or wrong[base]: sys.exit(long(base) + ' is not right in every run, so nothing can be compared with it')
random.seed(1)
def boot(x, n=10000):
    m = sorted(st.median(random.choices(x, k=len(x))) for _ in range(n)); return m[int(.025 * n)], m[int(.975 * n)]
slots = sorted(full[0][names[0]]['cut']); turns = {}
for s in slots: turns.setdefault(s // 4, []).append(s)
turns = list(turns.values()); draws = [random.choices(turns, k=len(turns)) for _ in range(4000)]
med = {n: {s: {k: st.median(f[n]['cut'][s][k] for f in full) for k in K} for s in slots} for n in names}
first = full[0][names[0]]['cut']
out = dict(window=rows[0]['window'], first=slots[0], last=slots[-1], slots=len(slots), tx=sum(first[s]['n'] for s in slots), units=sum(first[s]['units'] for s in slots), rounds=len(full), base=long(base), broken={long(n): v for n, v in broken.items()}, arms={})
print('window %(window)s, slots %(first)d to %(last)d: %(slots)d blocks, %(tx)d transactions, %(units)d compute units, %(rounds)d rounds, compared with %(base)s' % out)
print('%-27s %-6s' % ('', 'right') + ''.join(' | %-51s' % x for x in ('tx: transactions', 'nosig: without signature checks', 'vm: inside programs')) + ' | compile   memory')
print('%-34s' % '' + ' |      ms  rounds              slots               ' * 3 + ' |     ms       MB')
for n in names:
    v = [f[n] for f in full]; ok = sum(r['match'] for r in v); a = dict(match=ok, of=ok + wrong[n] + len(broken.get(n, []))); out['arms'][long(n)] = a
    if a['match'] < a['of']: # RULES.md, line 30: no speed figure
        print('%-27s %-6s | not right in every run, so no figures' % (long(n), '%d/%d' % (a['match'], a['of'])))
        continue
    for k in K:
        x = [r['sum'][k] for r in v]; a[k] = dict(ms=round(st.median(x), 3), min=round(min(x), 1), max=round(max(x), 1))
        q = [f[base]['sum'][k] / f[n]['sum'][k] for f in full]; b = boot(q); a[k]['rounds'] = [round(st.median(q), 6), round(b[0], 6), round(b[1], 6)]
        t = lambda d: sum(med[base][s][k] for g in d for s in g) / sum(med[n][s][k] for g in d for s in g)
        z = sorted(t(d) for d in draws); a[k]['slots'] = [round(t(turns), 6), round(z[100], 6), round(z[3899], 6)]
        a[k]['slower'] = sum(med[n][s][k] > med[base][s][k] for s in slots)
    for k in ('prefill', 'proc', 'rss', 'ghz', 'rate', 'foreign'):
        x = [r[k] for r in v if r.get(k) is not None]
        if x: a[k] = round(st.median(x), 3)
    print('%-27s %-6s' % (long(n), '%d/%d' % (a['match'], a['of'])) + ''.join(' | %7.1f %5.2fx [%.2f, %.2f] %5.2fx [%.2f, %.2f]' % (a[k]['ms'], *a[k]['rounds'], *a[k]['slots']) for k in K) + ' | %6s %8.0f' % ('%.0f' % a['prefill'] if a.get('prefill') else '-', a.get('rss', 0)))
worse = ['%s in %d (%s)' % (n, a[k]['slower'], k) for n, a in out['arms'].items() for k in K if k in a and a[k]['slower']]
print('blocks in which a contestant was slower than %s: %s' % (long(base), ', '.join(worse) or 'none'))
if 'json' in opt: json.dump(out, open(opt['json'], 'w'), indent=1)
