#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""table.py FILE.jsonl ... [rounds=N] [base=agave] [only=NAME,..] [json=FILE] [blocks=1] : the tables of a race, from its raw lines, as RULES.md wants them

For every contestant: seconds from the start of the first block to the bank hash of the last one (median of the rounds, fastest and slowest), and "times as fast
as BASE": the median of the ratios within the rounds, with the smallest and the largest. Ratios are cut off, not rounded. Sorted by time.

- A second clock stops when the housekeeping behind the replay is done, too. If it stops more than 1 % later for Fang in its median round, it is the one that counts.
- A line with "disturbed" is a run in which something else on the PC went over a limit that was set before. The run that repeats it stands behind it in the same round.
  A round counts if every contestant has an undisturbed run in it. If there are such lines, a second table has all runs.
- With rounds=N the first N rounds that count are the result, also if more were run. The race had rounds=3. Without it every round that counts is in the table.
- A contestant with one run that is not right gets no figures, whatever the reason was, disturbed or not.
- A contestant that shares no round with BASE (one run behind the race, from a second FILE) gets the ratio of the two medians instead.
- A contestant with a program of its own (Emberdancer) has only the time from block to hash and its memory; the other places stay empty.
json=FILE writes all numbers; blocks=1 also prints the slowest blocks, if the lines have the time of every block (up to 256 blocks)."""
import json, math, statistics as st, sys

opt = dict(a.split('=', 1) for a in sys.argv[1:] if '=' in a)
files = [a for a in sys.argv[1:] if '=' not in a]
if not files:
    sys.exit(__doc__)
lines = [dict(json.loads(l), file=i) for i, f in enumerate(files) for l in open(f)]
only = {x for x in opt.get('only', '').split(',') if x}
lines = [l for l in lines if not only or l['name'] in only]
if not lines:
    sys.exit('no lines')
names = list(dict.fromkeys(l['name'] for l in lines))
base = opt.get('base', 'agave' if 'agave' in names else names[0])
if base not in names:
    sys.exit('no lines of ' + base)
if len({(l['window'], l.get('slots')) for l in lines}) > 1:
    sys.exit('these lines are about different blocks')


def cut(x):
    """two places, cut off and not rounded"""
    return '%.2f' % (math.floor(x * 100 + 1e-9) / 100)


def counting_clock(lines):
    """which of the two clocks counts"""
    mine = sorted((l['result'] for l in lines if l['name'] == 'fang' and l['right']), key=lambda x: x['ms'])
    x = mine[len(mine) // 2] if mine else {}
    return 'ms_until_all_is_cleaned' if x.get('ms_until_all_is_cleaned', 0) > 1.01 * x.get('ms', 0) else 'ms'


def round_of(line):
    return line['file'], line['round']


def rounds_that_count():
    """those in which every contestant has an undisturbed run. Whoever has a run that is not right gets no time in any case; so the others decide which rounds count.
    Runs without BASE beside them are no round of a race: there each contestant stands for itself. The second set: rounds that count, too, but came behind the first N"""
    seen, wrong = {}, {l['name'] for l in lines if not l['right']}
    for l in lines:
        seen.setdefault(round_of(l), {}).setdefault(l['name'], []).append(not l.get('disturbed'))
    good = [r for r in sorted(seen) if base not in seen[r] or all(any(v) for n, v in seen[r].items() if n not in wrong)]
    of_race = [r for r in good if base in seen[r]]
    late = set(of_race[int(opt.get('rounds', 0)) or len(of_race):])
    return set(good) - late, late


def checker(line):
    """what the checker of Fang's machine code said in this run. A program that has only the compiler of Fang says it in a line of its own when it ends"""
    own = [json.loads(x[x.index('checker {') + 8:]) for x in line.get('rows') or [] if isinstance(x, str) and 'checker {' in x]
    return (line['result'].get('fang') or {}).get('checker') or (own or [{}])[0]


def table(lines):
    out = {}
    lines_of = {n: [l for l in lines if l['name'] == n] for n in names}
    rounds = {n: {} for n in names}  # the seconds of the right runs, by round
    for l in lines:
        if l['right']:
            rounds[l['name']].setdefault(round_of(l), []).append(l['result'].get(clock, l['result']['ms']) / 1e3)
    for n in names:
        mine = lines_of[n]
        a = out[n] = dict(runs=len(mine), right=sum(l['right'] for l in mine))
        if not mine or a['right'] < a['runs']:
            continue
        s, v = [x for r in rounds[n].values() for x in r], [l['result'] for l in mine]
        middle = lambda f: st.median(f(x) for x in v)
        a.update(seconds=st.median(s), fastest=min(s), slowest=max(s), all_seconds=[round(x, 3) for x in s],
                 ms_per_block=middle(lambda x: x.get(clock, x['ms']) / x['blocks']), memory_mb=max(x['most_memory_mb'] for x in v),
                 # processors that worked for other programs, in the worst run; null: not measured in every run
                 foreign=max(l['foreign'] for l in mine) if all(l.get('foreign') is not None for l in mine) else None)
        if all('steps_ms' in x for x in v):
            a.update(until_hash=middle(lambda x: x['ms'] / 1e3), until_cleaned=middle(lambda x: x['ms_until_all_is_cleaned'] / 1e3), processor_seconds=middle(lambda x: x['processor_ms'] / 1e3),
                     half=middle(lambda x: x['ms_per_block']['half']), of_100=middle(lambda x: x['ms_per_block']['of_100']),
                     worst=middle(lambda x: x['ms_per_block']['worst']), quarters=[middle(lambda x: x['ms_of_quarters'][i] / 1e3) for i in range(4)],
                     steps={k: middle(lambda x: x['steps_ms'][k] / x['blocks']) for k in v[0]['steps_ms']})
        code = [(x.get('engine_report') or {}).get('later') or {} for x in v]
        if all('units_own' in c and 'who' in c for c in code):
            # who ran the programs: Fang's own checked code, the code of Agave's compiler, the interpreter. Shares in percent (medians) of the instructions that
            # programs executed; what system calls charge is no part of that. A run in Fang's own code can hand some steps to the interpreter. Then the programs
            # by what they had at the end. Runs of a transaction that were thrown away and repeated are counted, too
            inside = [(c.get('steps_inside_own') or [0])[0] for c in code]
            units = [[c['units_own'] - i, c['units_agave'], c['units_interpreter'] + i] for c, i in zip(code, inside)]
            a.update(instructions_percent=[st.median(100 * u[i] / sum(u) for u in units) for i in range(3)], programs=[st.median(c['who'][2 - i] for c in code) for i in range(3)])
        seen = [checker(l) for l in mine]
        if all('asked' in c for c in seen):
            # the checker of Fang's machine code: how often it was asked and what it said. Never asked means that Fang's compiler made nothing in this run
            # The number `refused` in a result line is asked minus accepted, and a check can still be running when the clock stops. A refusal always leaves a line in `log`
            no = [sum(': refused, reason' in l for l in c['log']) if 'log' in c else c['refused'] for c in seen]
            a.update(checker={k: st.median(c[k] for c in seen) for k in ('asked', 'accepted', 'ms')})
            # programs that it was not asked about, because Fang's compiler does not take them
            a['checker'].update({k: st.median(c[k] for c in seen) for k in ('agave', 'interpreter') if all(k in c for c in seen)})
            a['checker'].update(refused=st.median(no), not_done=st.median(c['asked'] - c['accepted'] - r for c, r in zip(seen, no)))
        r = [st.median(rounds[base][k]) / st.median(x) for k, x in rounds[n].items() if k in rounds[base]]
        if r and all(l['right'] for l in lines_of[base]):
            a.update(rounds=len(r), ratio=st.median(r), smallest=min(r), largest=max(r))
    for a in out.values():
        if 'seconds' in a and 'ratio' not in a and 'seconds' in out[base]:
            a['ratio_of_medians'] = out[base]['seconds'] / a['seconds']
    return dict(sorted(out.items(), key=lambda x: x[1].get('seconds', math.inf)))


def show(t):
    print('%-18s %-6s %9s %19s  %-22s %9s %9s %9s %8s' % ('', 'right', 'seconds', 'fastest to slowest', 'times as fast as ' + base[:5], 'cleaned', 'ms/block', 'processor', 'memory'))
    for n, a in t.items():
        head = '%-18s %-6s' % (n, '%d/%d' % (a['right'], a['runs']))
        if 'seconds' not in a:
            print(head, '  not right in every run, so no figures' if a['runs'] else '  no run that counts')
            continue
        ratio = '%6s (%s to %s)' % (cut(a['ratio']), cut(a['smallest']), cut(a['largest'])) if 'ratio' in a else '%6s (of medians)' % cut(a['ratio_of_medians']) if 'ratio_of_medians' in a else '-'
        print(head, '%9.2f %19s  %-22s %9s %9.2f %9s %5.0f MB' % (a['seconds'], '%.2f to %.2f' % (a['fastest'], a['slowest']), ratio, '%.2f' % a['until_cleaned'] if 'steps' in a else '-', a['ms_per_block'], '%.0f s' % a['processor_seconds'] if 'steps' in a else '-', a['memory_mb']))
    good = {n: a for n, a in t.items() if 'steps' in a}
    if not good:
        return
    print('\nmilliseconds per block, by step (medians over the runs)\n%-18s' % '' + ''.join('%15s' % k for k in next(iter(good.values()))['steps']))
    for n, a in good.items():
        print('%-18s' % n + ''.join('%15.3f' % v for v in a['steps'].values()))
    for n, a in good.items():
        if 'programs' in a:
            print('\n%s: programs with its own checked code %.0f, with the code of Agave\'s compiler %.0f, only in the interpreter %.0f; share of the instructions that programs executed %.2f %%, %.2f %%, %.2f %%' % (n, *a['programs'], *a['instructions_percent']))
        if 'checker' in a:
            print('%s: the checker was asked about the machine code of a program %.0f times, accepted it %.0f times and refused it %.0f times%s, in %.0f ms on its threads' % (
                n, *(a['checker'][k] for k in ('asked', 'accepted', 'refused')), ', and was not done with %.0f when the clock stopped' % a['checker']['not_done'] if a['checker']['not_done'] else '', a['checker']['ms']))
    print('\nseconds of the four quarters of the window; milliseconds of a block: half of them, 99 of 100, the slowest one\n%-18s' % '' + ''.join('%9s' % ('%d.' % i) for i in range(1, 5)) + '%12s%9s%10s' % ('half', '99 %', 'slowest'))
    for n, a in good.items():
        print('%-18s' % n + ''.join('%9.2f' % q for q in a['quarters']) + '%12.2f%9.2f%10.1f' % (a['half'], a['of_100'], a['worst']))


good, late = rounds_that_count()
# a run that is not right stays, disturbed or not, and in whatever round: nothing from outside may change a result
counted = [l for l in lines if not l['right'] or round_of(l) in good and not l.get('disturbed')]
clock = counting_clock(counted)
first = lines[0]
r = next((l['result'] for l in lines if l['result'] and 'steps_ms' in l['result']), None) or sys.exit('no run came to its end')
out = dict(window=first['window'], blocks=r['blocks'], transactions=r['transactions'], compute_units=r['compute_units'], cpus=first['cpus'], base=base, clock=clock)
print('window %(window)s: %(blocks)d blocks, %(transactions)d transactions, %(compute_units)d compute units' % out)
wrong = [(l['round'], l['name'], l['wrong'] or l.get('text')) for l in lines if not l['right']]
for x in wrong:
    print('NOT RIGHT: round %d, %s: %s' % x)
if wrong:
    out['not_right'] = [dict(round=r, name=n, why=str(why)) for r, n, why in wrong]
if clock != 'ms':
    print('The housekeeping ends more than 1 % later for Fang, so all seconds are those until it was done')
disturbed = [l for l in lines if l.get('disturbed')]
if disturbed or late:
    for l in disturbed:
        print('disturbed: round %d, %s: %s' % (l['round'], l['name'], l['disturbed']))
    out['disturbed_runs'] = [dict(round=l['round'], name=l['name'], why=l['disturbed']) for l in disturbed]
    out['rounds_that_do_not_count'] = sorted({l['round'] for l in lines if round_of(l) not in good | late})
    out['rounds_behind'] = sorted(r for _, r in late)
    names_of = lambda k, words: ', and without %s: %s' % (words, ', '.join(map(str, out[k]))) if out[k] else ''
    print('\nWithout the disturbed runs' + names_of('rounds_that_do_not_count', 'the rounds that do not count') + names_of('rounds_behind', 'the rounds behind the first %s that count' % opt.get('rounds')))
    out['contestants'] = table(counted)
    show(out['contestants'])
    print('\nAll runs')
    out['with_disturbed_runs'] = table(lines)
    show(out['with_disturbed_runs'])
else:
    out['contestants'] = table(lines)
    show(out['contestants'])
if opt.get('blocks'):
    for n in names:
        v = [l['result']['ms_of_blocks'] for l in lines if l['name'] == n and l['right'] and l['result'].get('ms_of_blocks')]
        if v:
            m = [st.median(x) for x in zip(*v)]
            print('\n%s, slowest blocks (number in the window, ms):' % n, ', '.join('%d %.1f' % (i + 1, m[i]) for i in sorted(range(len(m)), key=lambda i: -m[i])[:8]))
if opt.get('json'):
    json.dump(out, open(opt['json'], 'w'), indent=1)
    open(opt['json'], 'a').write('\n')
