#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""fill.py [NAME=FILE ...] : puts the measured numbers of results/ into README.md, in the places that are marked with two at signs on both sides

NAME=FILE copies FILE to results/NAME.txt before that. The files are what the programs have said, with the names that day.sh gives them:
  day-agave, day-fang-1, day-fang-2 ...          ./day.sh day agave fill fang: the whole day, every run that was made, in their order
  small-agave, small-hashes, small-fang-1 ...    ./day.sh small: the 60 blocks
  day-nocard-1, small-nocard-1 ...               ./day.sh day nocard, ./day.sh small nocard: the processor checks the signatures
  small-single-agave, small-single-1 ...         ./day.sh small single: a block is read only when the one before it is finished
With OUT=results day.sh writes them there itself.
The page with the marks is kept as tools/README.marks, so this can be called again. If README.md was edited after it was filled, it stops instead of losing the edit."""
import glob, hashlib, json, os, re, shutil, subprocess, sys, time

here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
page, marks, results = (os.path.join(here, x) for x in ('README.md', 'tools/README.marks', 'results'))
for a in sys.argv[1:]:
    name, file = a.split('=', 1)
    shutil.copy2(file, f'{results}/{name}.txt')

AGAVE_BEST = 12, 14  # results/agave-settings.txt
read = lambda f: open(f, encoding='utf-8').read()
digest = lambda t: hashlib.sha256(t.encode()).hexdigest()
text = read(page)
if '@@' not in text:
    text, _, written = read(marks).rpartition('\n')
    if written != digest(read(page)):
        sys.exit('STOP: README.md was edited after it was filled. Put the edit into tools/README.marks too, delete the last line there, and copy it to README.md')


def runs(name):
    """The runs called NAME or NAME-1, NAME-2 ..., each of them with the right result."""
    out = []
    files = [f for f in glob.glob(f'{results}/{name}*.txt') if re.fullmatch(rf'{name}(-\d+)?\.txt', os.path.basename(f))]
    for f in sorted(files, key=lambda f: (len(f), f)):
        t = read(f)
        if re.search(r'/home/|/mnt/|[A-Z]:\\|Users', t):
            sys.exit(f'STOP: {f} has a private path in it')
        found = re.search(r'^RESULT (\{.*\})$', t, re.M)
        if not found or re.search(r'^WRONG', t, re.M) or not re.search(r'^BOOKS \d+ accounts hold exactly', t, re.M) or not re.search(r'^(RIGHT|RECORDED) ', t, re.M):
            sys.exit(f'STOP: {f} is not a run with the right result')
        out.append((json.loads(found[1]), f))
    return out


def by_card(r):
    """Did the graphics card check every signature of this run?"""
    card = r['engine_report'].get('card')
    return bool(card) and card['broken'] is None and card['blocks_given_back'] == 0 and card['signatures'] == r['transactions']


def speed(r):
    return f'{int(r["transactions"] / r["ms"] * 1000):,}'


def span(list_):
    times = sorted(r['ms'] / 1000 for r, _ in list_)
    return f'{times[0]:.2f} to {times[-1]:.2f} seconds' if len(times) > 1 else f'{times[0]:.2f} seconds'


def busy(r):
    return f'{r["processor_ms"] / r["ms"]:.0f}'


def row(name, r):
    p = r['ms_per_block']
    return (f'| {name} | {r["ms"] / 1000:.2f} | {speed(r)} | {p["half"]:.1f} ms | {p["worst"]:.0f} ms | {r["ms_until_all_is_cleaned"] / 1000:.2f} | '
            f'{r["most_memory_mb"] / 1000:.1f} GB |')


fang, agave, day_plain, small, plain, single, small_agave, single_agave = (
    runs(n) for n in ('day-fang', 'day-agave', 'day-nocard', 'small-fang', 'small-nocard', 'small-single', 'small-agave', 'small-single-agave'))
new = {}
for name, list_ in (('day-fang', fang), ('small-fang', small), ('small-single', single)):
    if not all(by_card(r) for r, _ in list_):
        sys.exit(f'STOP: in a run of {name} the graphics card has not checked every signature')
if any(r['engine_report'].get('card') for r, _ in day_plain + plain):
    sys.exit('STOP: a run without the card has used it')
for list_ in (agave, small_agave, single_agave):
    for r, f in list_:
        if (r['threads']['solScHandleV'][0], r['threads']['check'][0]) != AGAVE_BEST:
            sys.exit(f'STOP: {f} is not with the best setting for Agave, {AGAVE_BEST[0]} threads for swaps and {AGAVE_BEST[1]} for signatures')
for list_ in (fang, day_plain, small, plain, single):
    for _, f in list_:
        if 'and the compute units of every block are those of the window' not in read(f):
            sys.exit(f'STOP: {f} is of an older version, which did not compare the compute units')
if fang:
    order = sorted((r for r, _ in fang), key=lambda r: r['ms'])
    middle = order[len(order) // 2]
    assert all((r['transactions'], r['blocks']) == (44_018_916, 2516) for r, _ in fang + agave), 'not the whole day'
    new['SECONDS'] = f'{middle["ms"] / 1000:.1f}'
    new['PER_SECOND'] = speed(middle)
    new['FANG_WORK'], new['FANG_BUSY'] = f'{middle["processor_ms"] / 1000:,.0f}', busy(middle)
    new['DATE'] = '{0.tm_mday} {1} {0.tm_year},'.format((d := time.localtime(os.path.getmtime(fang[0][1]))), time.strftime('%B', d))
if agave:
    r = min((r for r, _ in agave), key=lambda r: r['ms'])
    s = round(r['ms'] / 1000)
    new['AGAVE'] = f'{s // 60} minutes and {s % 60} seconds'
    new['AGAVE_WORK'], new['AGAVE_BUSY'] = f'{r["processor_ms"] / 1000:,.0f}', busy(r)
if fang and agave:
    new['TIMES'] = f'{int(r["ms"] / middle["ms"] * 10) / 10:.1f}'  # cut off, not rounded up
    new['RUNS_TABLE'] = '\n'.join(
        ['| | seconds | swaps a second | half of the blocks took less than | the slowest block | seconds until all is cleaned up | memory at most |', '|---|---|---|---|---|---|---|']
        + [row(f'Fang, run {i}', r) for i, (r, _) in enumerate(fang, 1)] + [row('Fang without the graphics card', r) for r, _ in day_plain] + [row('Agave as published' + (f', run {i}' if len(agave) > 1 else ''), r) for i, (r, _) in enumerate(agave, 1)])
if fang and agave:
    # the later clock: when also the work behind the replay is done
    late, late_agave = middle['ms_until_all_is_cleaned'], r['ms_until_all_is_cleaned']
    new['LATE'], new['LATE_MORE'] = f'{late / 1000:.1f}', f'{(late / middle["ms"] - 1) * 100:.0f}'
    new['LATE_PER_SECOND'], new['LATE_TIMES'] = f'{int(middle["transactions"] / late * 1000):,}', f'{int(late_agave / late * 10) / 10:.1f}'
if day_plain and agave:
    slow = max(r['ms'] for r, _ in day_plain)
    new['PLAIN'], new['PLAIN_TIMES'] = f'{slow / 1000:.1f}', f'{int(agave[0][0]["ms"] / slow * 10) / 10:.1f}'
if small:
    line = subprocess.run([sys.executable, '-B', f'{here}/tools/report.py', results, 'small', f'{results}/hashes.txt'], capture_output=True, text=True)
    if line.returncode:
        sys.exit(line.stdout + line.stderr)
    new['SMALL'] = line.stdout.strip()
if day_plain and small and plain and small_agave:
    new['NO_CARD'] = (f'{span(day_plain)} for the whole day (`./day.sh day nocard`), and that is {int(agave[0][0]["ms"] / max(r["ms"] for r, _ in day_plain) * 10) / 10:.1f} times as fast as Agave. '
                      f'The 60 blocks took {span(plain)} instead of {span(small)}, and Agave takes {span(small_agave)} for them.')
if small and single and small_agave and single_agave:
    new['ONE_BY_ONE'] = (f'So we also ran the 60 blocks with a switch that lets a program read a block only when the one before it is finished (`./day.sh small single`). '
                         f'Fang needed {span(single)} that way instead of {span(small)}, and Agave {span(single_agave)} instead of {span(small_agave)}.')

done = text
for name, value in new.items():
    done = done.replace(f'@@{name}@@', value)
left = sorted(set(re.findall(r'@@(\w+)@@', done)))
if left:
    print('left as marks, because results/ has no files for them:', ', '.join(left))
open(marks, 'w', encoding='utf-8').write(f'{text}\n{digest(done)}')
open(page, 'w', encoding='utf-8').write(done)
print('filled:', ', '.join(f'{k} = {v}' for k, v in new.items() if '\n' not in v))
