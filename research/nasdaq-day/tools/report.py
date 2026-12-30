#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""report.py OUT NAME HASHES : one line about the runs of day.sh. Ends with an error if anything is not the same"""
import glob, json, re, sys

out, name, published = sys.argv[1:4]


def result(file):
    text = open(file, encoding='utf-8', errors='replace').read()
    found = re.search(r'^RESULT (\{.*\})$', text, re.M)
    if not found:
        sys.exit(f'STOP: no result in {file}')
    return json.loads(found[1]), text


agave, said = result(f'{out}/{name}-agave.txt')
books = re.search(r'^BOOKS (\d+) accounts hold exactly', said, re.M)
fang = [result(f) for f in sorted(glob.glob(f'{out}/{name}-fang-*.txt'))]
if not fang:
    sys.exit('STOP: Fang has not run')
swaps, blocks = agave['transactions'], agave['blocks']
for r, text in fang:
    right = re.search(r'^RIGHT (\d+) bank hashes and the compute units of every block are those of the window; (\d+) transactions, 0 of them failed', text, re.M)
    if not (right and [int(right[1]), int(right[2])] == [blocks, swaps] and books and re.search(rf'^BOOKS {books[1]} accounts hold exactly', text, re.M)):
        sys.exit('STOP: not every run of Fang came to the same result as Agave')
mine = open(f'{out}/{name}-hashes.txt').read().splitlines()
if open(published).read().splitlines()[:blocks] != mine:
    sys.exit(f'STOP: Fang and Agave agree here, but these are other blocks than ours: {out}/{name}-hashes.txt is not the beginning of {published}')
times = sorted(r['ms'] / 1000 for r, _ in fang)
speed = lambda s: f'{swaps / s:,.0f} a second'
which = f'{times[0]:.2f} s ({speed(times[0])})' if len(times) == 1 else f'{times[0]:.2f} to {times[-1]:.2f} s ({speed(times[len(times) // 2])} in the middle one of {len(times)} runs)'


def signatures(r):
    """who has checked them in this run"""
    card = r['engine_report'].get('card')
    if not card:
        return 'the processor'
    if card['broken'] or card['blocks_given_back'] or card['signatures'] != swaps:
        return f'the graphics card and the processor, because the card did not do all of them ({card["broken"] or "it reported no error"})'
    return 'the graphics card'


print(f'{name}: {swaps:,} swaps in {blocks:,} blocks. Agave {agave["ms"] / 1000:.2f} s ({speed(agave["ms"] / 1000)}). Fang {which}, signatures checked by '
      f'{" or ".join(sorted({signatures(r) for r, _ in fang}))}. All {blocks:,} state hashes are the same, also as in results/hashes.txt, and all {int(books[1]):,} accounts hold what the list says.')
