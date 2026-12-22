#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""facts.py FILE.jsonl [from=SLOT] : the numbers of the texts that are not in the table, worked out from the raw lines
  race/facts.py results/main.jsonl from=484198511
Every number is the median over the rounds unless it says something else."""
import sys, json, statistics as st
from names import long
opt = dict(a.split('=', 1) for a in sys.argv[1:] if '=' in a); files = [a for a in sys.argv[1:] if '=' not in a]
if not files: sys.exit(__doc__)
lo = int(opt.get('from', 0)); by = {}; rows = [r for f in files for r in map(json.loads, open(f))]
bad = {r['spec'] for r in rows if not (r['match'] and r.get('slots'))} # RULES.md, line 30: no speed figure
for n in sorted(bad): print(long(n) + ' is not right in every run, so no figures')
if rows[0]['spec'] in bad: sys.exit('nothing can be compared with it')
rows = [r for r in rows if r['spec'] not in bad]
for r in rows:
    s = [x for x in r['slots'] if x['slot'] >= lo]; q = {k: sum(x[k] for x in s) for k in ('tx', 'nosig', 'vm', 'others', 'faults')}
    q.update(sig=q['tx'] - q['nosig'], rest=q['nosig'] - q['vm'], prefill=r['prefill'], rss=r['rss'], between=(r['whole'] - r['tx']) / len(r['slots']), per={x['slot']: x for x in s})
    by.setdefault(r['round'], {})[long(r['spec'])] = q
names = list(dict.fromkeys(long(r['spec']) for r in rows)); full = [by[k] for k in sorted(by) if len(by[k]) == len(names)]; A = names[0]
med = lambda f: st.median(f(x) for x in full); times = lambda v: '%.2fx' % v
slots = sorted(full[0][A]['per']); block = {n: {s: {k: st.median(f[n]['per'][s][k] for f in full) for k in ('tx', 'nosig', 'vm')} for s in slots} for n in names}
total = lambda n, g, k: sum(block[n][s][k] for s in g); together = lambda n, g: times(total(A, g, 'vm') / total(n, g, 'vm')) if g else '-'
print('1. Milliseconds by part\n   %-42s %8s %8s %8s %8s   %s' % ('', 'tx', 'signat.', 'programs', 'rest', 'single blocks, tx, against ' + A))
for n in names:
    z = sorted(block[A][s]['tx'] / block[n][s]['tx'] for s in slots); print('   %-42s %8.0f %8.0f %8.0f %8.0f   %s to %s' % (n, *(med(lambda f: f[n][k]) for k in ('tx', 'sig', 'vm', 'rest')), times(z[0]), times(z[-1])))
print('2. Round by round, tx')
for n in names: print('   %-42s' % n + ' '.join('%6.0f' % f[n]['tx'] for f in full))
for n in names[1:]: print('   %-42s' % (n + ', times') + ' '.join('%6.2f' % (f[A]['tx'] / f[n]['tx']) for f in full))
for n in names: print('   %-42s' % (n + ', page faults') + ' '.join('%6d' % f[n]['faults'] for f in full))
print('3. Other ways to count, tx against %s\n   %-42s %10s %14s %16s %18s %18s' % (A, '', 'as raced', 'with hashing', 'with compiling', 'same signatures', 'same rest'))
for n in names[1:]:
    print('   %-42s %10s %14s %16s %18s %18s' % (n, times(med(lambda f: f[A]['tx'] / f[n]['tx'])), times(med(lambda f: (f[A]['tx'] + f[A]['others']) / (f[n]['tx'] + f[n]['others']))),
          times(med(lambda f: (f[A]['tx'] + f[A]['prefill']) / (f[n]['tx'] + f[n]['prefill']))), times(med(lambda f: f[A]['tx'] / (f[n]['tx'] - f[n]['sig'] + f[A]['sig']))), times(med(lambda f: f[A]['tx'] / (f[n]['tx'] - f[n]['rest'] + f[A]['rest']))) if n.split(',')[0].split(' ')[0] in ('agave-next', 'lean-svm-jit', 'trjitt', 'rattlesnake-engine', 'rattlesnake-engine-nofiles') else '-'))
print("   with hashing: the time in which Agave hashed accounts on other cores while the clock ran is added on both sides\n   with compiling: the time before the first clock (most of it compiling, six threads) is added on both sides; rough, because another run was loading beside it"
      "\n   same signatures, same rest: worked out, not measured: the time for signature checks, or the time outside programs and signature checks, is set to that of %s" % A)
print('4. Beside the clock\n   %-42s %14s %28s %10s %22s' % ('', 'hashing, ms', 'before the clock, s', 'memory, GB', 'between two blocks, ms'))
for n in names: v = [f[n]['prefill'] / 1e3 for f in full]; print('   %-42s %14.0f %28s %10.1f %22.2f' % (n, med(lambda f: f[n]['others']), '%.1f (%.1f to %.1f)' % (st.median(v), min(v), max(v)), med(lambda f: f[n]['rss']) / 1024, med(lambda f: f[n]['between'])))
print('5. Blocks in which a contestant was slower than %s, by the time inside programs' % A)
for n in names[1:]:
    q = {s: block[A][s]['vm'] / block[n][s]['vm'] for s in slots}; g = [[s for s in slots if q[s] >= 1.5], [s for s in slots if q[s] < 1.5]]; w = sum(q[s] < 1 for s in slots)
    if w: print('   %-42s %d of %d; %d blocks with 1.5x or more: together %s; %d blocks with less: together %s' % (n, w, len(slots), len(g[0]), together(n, g[0]), len(g[1]), together(n, g[1])))
f = sorted(r['foreign'] for r in rows if r.get('foreign') is not None); s = [r['gate']['frozen'] for r in rows if r.get('gate')]
print('6. The machine: %.1f to %.1f processors (median %.1f) worked for others during a run' % (f[0], f[-1], st.median(f)) + ('; %d to %d processes of the project were stopped while a clock ran' % (min(s), max(s)) if s else ''))
