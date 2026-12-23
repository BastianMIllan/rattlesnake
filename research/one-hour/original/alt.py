#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""alt.py ROUNDS TAG SPEC ... : timed runs of several contestants in turn (order rotates and reverses), one line per run in log/alt-TAG.jsonl.
SPEC = NAME=ARM[:word ...] with the words of run.py. At the end a table: median, smallest, half of the runs lie between; the ratio to the first one
is the median of the ratios within the rounds.
A run that was disturbed (rules in record.py, its time is not looked at) is repeated at once, at most twice; its row stays in the file with the reasons.
A wrong run is never repeated, disturbed or not; if it was that of a contestant with the word MEASURE=1, the series ends.
The same TAG again adds rounds behind those that are there.
Whole hours: with the word TIMED=long in every SPEC.
alt.py table TAG: the table once more. alt.py rounds TAG: the rounds in which every contestant has an undisturbed (or a wrong) run.
TELL=FILE in the environment: one line per run goes there, too, without its time, for those who shall not know it yet."""
import fcntl, json, os, statistics as st, sys, time
from pathlib import Path

from run import LOCK, ROOM, give_back, reserve, run
import memticket

HERE = Path(__file__).resolve().parent.parent


def disturbed(row):
    return row.get('machine', {}).get('disturbed', [])


def rounds(path):
    """the rounds that count: every contestant has an undisturbed run in it, or a wrong one, which nothing replaces"""
    runs = [json.loads(l) for l in open(path)]
    calm = {(r['round'], r['name']) for r in runs if not disturbed(r) or not r['right']}
    return [n for n in sorted({r['round'] for r in runs}) if all((n, r['name']) in calm for r in runs)]


def table(path, first=None):
    runs = [json.loads(l) for l in open(path)]
    names = list(dict.fromkeys(r['name'] for r in runs))
    first = first or names[0]
    ms = lambda r: r['result']['ms']
    good = lambda n: {r['round']: ms(r) for r in runs if r['name'] == n and r['right'] and not disturbed(r)}
    base = good(first)
    print('%-22s %4s %9s %9s %19s %7s  wrong' % ('', 'runs', 'median', 'best', 'middle half', 'ratio'))
    for n in names:
        g = good(n)
        bad = sum(r['name'] == n and not r['right'] for r in runs)
        if not g:
            print('%-22s %4d  no right run, wrong %d' % (n, 0, bad))
            continue
        v = sorted(g.values())
        q = lambda s: v[round((len(v) - 1) * s)]
        ratios = [base[r] / g[r] for r in g if r in base]
        print('%-22s %4d %9.1f %9.1f %9.1f %9.1f %7.3f  %d' % (n, len(v), st.median(v), v[0], q(.25), q(.75), st.median(ratios) if ratios else 0, bad))


def series(jobs, path, long, seconds=90):
    """Runs the jobs in turns: each turn takes the timing lock and gives it back after `seconds`. For a turn it reserves its memory (for a whole hour run.py does
    it), and without enough of it no run starts: a run on a full machine measures how the kernel looks for memory. None starts either while others still work."""
    gb, attempt, told = ROOM + 3, 0, False
    while jobs:
        if not long:
            reserve(gb - memticket.KEEP)
        with open(LOCK) as lock:
            if not long:
                fcntl.flock(lock, fcntl.LOCK_SH)
            begin, busy = time.monotonic(), 0
            while jobs and not busy and (long or time.monotonic() - begin < seconds and memticket.meminfo() > gb):
                r, name, words = jobs[0]
                z = run(words[0], ['TIMED=1'] + words[1:], locked=not long)
                if busy := z.get('busy', 0):
                    break
                with open(path, 'a') as f:
                    f.write(json.dumps(dict(z, name=name, round=r)) + '\n')
                m = z.get('machine', {}).get('average', {})
                print('%3d %-20s %s ms, foreign %s, stalls %s %s' % (r, name, z['result'] and z['result']['ms'], z.get('foreign'), m.get('stalls'),
                                                                  'DISTURBED ' + '; '.join(disturbed(z)) if disturbed(z) else ''), flush=True)
                if 'TELL' in os.environ:
                    with open(os.environ['TELL'], 'a') as f:
                        f.write('%s %s, round %d: %s%s\n' % (time.strftime('%H:%M:%S'), name, r, 'right' if z['right'] else 'WRONG: ' + str(z['wrong'] or z['text'][-1:]), ', disturbed: ' + '; '.join(disturbed(z)) if disturbed(z) else ', undisturbed'))
                if not z['right']:
                    print('WRONG', name, z.get('wrong'), z.get('text', [''])[-3:], flush=True)
                    if 'MEASURE=1' in words:
                        give_back()
                        sys.exit('%s is the measure of the others: the series ends' % name)
                attempt += 1
                if not z['right'] or not disturbed(z) or attempt == 3:
                    jobs.pop(0)
                    attempt = 0
        give_back()
        if busy and not told:
            print('%.1f processors work for others: the series waits until the machine is quiet' % busy, flush=True)
        told = busy > 0
        time.sleep(20 if busy else 1 if time.monotonic() - begin > 5 else 15)


if __name__ == '__main__':
    if sys.argv[1] == 'table':
        table(HERE / 'log' / ('alt-%s.jsonl' % sys.argv[2]), *sys.argv[3:4])
        sys.exit()
    if sys.argv[1] == 'rounds':
        print(*rounds(HERE / 'log' / ('alt-%s.jsonl' % sys.argv[2])))
        sys.exit()
    number, tag = int(sys.argv[1]), sys.argv[2]
    specs = [(s.split('=', 1)[0], s.split('=', 1)[1].split(':')) for s in sys.argv[3:]]
    path = HERE / 'log' / ('alt-%s.jsonl' % tag)
    begin = 1 + max([json.loads(l)['round'] for l in open(path)], default=-1) if path.exists() else 0
    jobs = []
    for r in range(begin, begin + number):
        k = r // 2 % len(specs)
        order = specs[k:] + specs[:k]
        jobs += [(r, name, words) for name, words in (order[::-1] if r % 2 else order)]
    long = any('TIMED=long' in words for _, words in specs)
    series(jobs, path, long)
    table(path)
