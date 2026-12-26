#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""race.py WINDOW [CONTESTANT ...] [--option ...] [KEY=VALUE ...] : the race script of ../one-hour, with the contestants and the folders of this one

  ./race.py windows/complected --rounds=1                     agave and fang once each, every run judged
  ./race.py windows/complected agave fang emberdancer         five rounds in turns, then the table
  ./race.py windows/complected --rounds=3 agave-warm fang-warm emberdancer-warm     the controls with everything compiled before the clock

It starts ../one-hour/replay/race.py, unchanged, with contestants.txt and bin/ of this folder; results go to results/mine.jsonl and
the account files of a run to work/files. Its --help has all options. The table is ../one-hour/results/table.py."""
import os, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOUR = Path(os.environ.get('HOUR') or HERE.parent / 'one-hour').resolve()
if len(sys.argv) < 2 or sys.argv[1] in ('-h', '--help'):
    print(__doc__ + '\n\n../one-hour/replay/race.py says:\n')
os.environ.setdefault('BIN', str(HERE / 'bin'))
os.environ.setdefault('CONTESTANTS', str(HERE / 'contestants.txt'))
ours = ['--out=%s' % (HERE / 'results/mine.jsonl'), '--tmp=%s' % (HERE / 'work/files')]
os.execv(sys.executable, [sys.executable, str(HOUR / 'replay/race.py')] + ours + sys.argv[1:])
