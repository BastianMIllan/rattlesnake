#!/usr/bin/env python3
"""table.py TAG [base=STOCK] [from=SLOT] [to=SLOT] [json=FILE] [skip=ROUND,..] : result of a race for the slots FROM..TO of the window (default: all)
For every arm: milliseconds (median over the rounds of the sum over the slots) and "times as fast as BASE":
  rounds  median of the ratios within the rounds, 95 % bootstrap interval over the rounds: how well this machine repeats it
  slots   ratio of the sums, slots as medians over the rounds, 95 % interval from drawing turns of four slots: how much it depends on the blocks
Clocks: tx (signatures, loading, execution, commit), nosig (without signatures), vm (inside programs)."""
import sys, json, random, statistics as st
from pathlib import Path
S = Path(__file__).resolve().parent
opt = dict(a.split('=', 1) for a in sys.argv[1:] if '=' in a); tag = [a for a in sys.argv[1:] if '=' not in a][0]
lo, hi, base = int(opt.get('from', 0)), int(opt.get('to', 1 << 60)), opt.get('base', 'STOCK')
rows = [json.loads(l) for t in tag.split('+') for l in open(S / 'log' / ('alt-%s.jsonl' % t))]
skip = {int(x) for x in opt.get('skip', '').split(',') if x}
K = ('tx', 'nosig', 'vm'); by = {}; broken = {}
for r in rows: # a run that ended without a result: said here and in the json; a contestant without any result has no numbers
    if not r.get('slots'): broken.setdefault(r['spec'], []).append([r['round'], str(r.get('err'))[:300]])
rows = [r for r in rows if r.get('slots')]; names = list(dict.fromkeys(r['spec'] for r in rows))
for n, v in broken.items(): print('NO RESULT: %s in %d runs, rounds %s: %s' % (n, len(v), [x[0] for x in v], v[0][1]))
for i, r in enumerate(rows):
    if r['round'] in skip: continue
    r['cut'] = {s['slot']: s for s in r['slots'] if lo <= s['slot'] <= hi}
    r['sum'] = {k: sum(s[k] for s in r['cut'].values()) for k in K}
    by.setdefault(r['round'], {})[r['spec']] = r
full = [by[k] for k in sorted(by) if len(by[k]) == len(names)]
random.seed(1)
def boot(x, n=10000):
    m = sorted(st.median(random.choices(x, k=len(x))) for _ in range(n)); return m[int(.025 * n)], m[int(.975 * n)]
slots = sorted(full[0][names[0]]['cut']); turns = {}
for s in slots: turns.setdefault(s // 4, []).append(s)
turns = list(turns.values()); draws = [random.choices(turns, k=len(turns)) for _ in range(4000)]
med = {n: {s: {k: st.median(f[n]['cut'][s][k] for f in full) for k in K} for s in slots} for n in names}
first = full[0][names[0]]['cut']
out = dict(tag=tag, window=rows[0]['window'], first=slots[0], last=slots[-1], slots=len(slots), tx=sum(first[s]['n'] for s in slots), units=sum(first[s]['units'] for s in slots), rounds=len(full), base=base, broken=broken, arms={})
print('window %(window)s slots %(first)d-%(last)d (%(slots)d) transactions %(tx)d units %(units)d rounds %(rounds)d' % out)
for n in names:
    v = [f[n] for f in full]; a = dict(match=sum(r['match'] for r in v), of=len(v)); out['arms'][n] = a
    for k in K:
        x = [r['sum'][k] for r in v]; a[k] = dict(ms=round(st.median(x), 1), min=round(min(x), 1), max=round(max(x), 1))
        q = [f[base]['sum'][k] / f[n]['sum'][k] for f in full]; b = boot(q); a[k]['rounds'] = [round(st.median(q), 3), round(b[0], 3), round(b[1], 3)]
        t = lambda d: sum(med[base][s][k] for g in d for s in g) / sum(med[n][s][k] for g in d for s in g)
        z = sorted(t(d) for d in draws); a[k]['slots'] = [round(t(turns), 3), round(z[100], 3), round(z[3899], 3)]
        a[k]['slower'] = sum(med[n][s][k] > med[base][s][k] for s in slots)
    for k in ('prefill', 'proc', 'rss', 'ghz', 'rate', 'foreign'):
        x = [r[k] for r in v if r.get(k) is not None]
        if x: a[k] = round(st.median(x), 3)
    print('%-9s match %d/%d' % (n, a['match'], a['of']), ' | '.join('%s %7.1f ms %5.2fx [%.2f %.2f] slots %5.2fx [%.2f %.2f] slower in %d' % (k, a[k]['ms'], *a[k]['rounds'], *a[k]['slots'], a[k]['slower']) for k in K), '| compile %s ms rss %s MB' % (a.get('prefill'), a.get('rss')))
if 'json' in opt: json.dump(out, open(opt['json'], 'w'), indent=1)
