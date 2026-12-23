#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""madeup.py FROM TO COUNT GAPS EMPTY : a chain with skipped slots and empty blocks (see madeup/src/main.rs), with the results of stock Agave filled in.
A transaction that cannot be charged any more makes its block invalid: it is left out, and everything starts again."""
import json, os, re, subprocess, sys
from pathlib import Path

BIN = Path(os.environ.get('BIN') or Path(__file__).resolve().parent.parent / 'bin')
tool, stock = BIN / 'madeup', BIN / 'agave'
args = sys.argv[1:6]
to = Path(args[1])
record = to.with_suffix('.record')
out = []
while True:
    print(subprocess.run([tool, 'shift', *args] + ([','.join('%d:%d' % x for x in out)] if out else []), check=True, capture_output=True, text=True).stdout, end='')
    r = subprocess.run([stock, to, '--engine=serial', '--files=%s-files' % to, '--record=%s' % record], capture_output=True, text=True).stdout
    if 'RECORDED' in r:
        break
    m = re.search(r'WRONG slot (\d+): transaction (\d+): (.*)', r)
    if not m:
        sys.exit(r[-2000:])
    line = next(l for l in (to / 'origin.txt').read_text().splitlines() if l.startswith(m[1] + ' '))
    block, left = line.split(' ', 2)[1:]
    out.append((int(block), json.loads(left)[int(m[2])]))
    print('left out: transaction %d of block %d: %s' % (out[-1][1], out[-1][0], m[3]), flush=True)
print(subprocess.run([tool, 'fill', to, record], check=True, capture_output=True, text=True).stdout, end='')
subprocess.run(['rm', '-r', '%s-files' % to, record])
