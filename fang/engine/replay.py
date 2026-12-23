#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""replay.py WINDOW [NAME=VALUE ..] : replays real blocks with bin/fang-checked, and says what the checker did

  fang/engine/replay.py research/block-race/blocks/SLOT                       the machine code that Fang writes for every program is checked
  fang/engine/replay.py research/block-race/blocks/SLOT RS_MISTAKE=byte:1     one wrong byte in the machine code of every program
  fang/engine/replay.py research/block-race/blocks/SLOT RS_CHECKED=0          nothing is checked: only for measurements

  --cpus A,B,..   the processors that load, compile and check; the blocks run on one of them     --bin DIR   where build.sh has put the program

One replay with every comparison of the race: each result has to be the recorded one, and each bank hash the one of the chain. README.md has the switches.
The settings are those of the contestant `rattlesnake` with RS_HUGETEXT=2 and RS_CHECKED=2. No times: a run with every comparison is slower."""
import argparse, json, sys, tempfile
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]; RACE = ROOT / 'research/block-race'
sys.path.insert(0, str(RACE / 'race')); sys.dont_write_bytecode = True
import race

def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('words', nargs='+', metavar='WINDOW or NAME=VALUE'); a.add_argument('--cpus'); a.add_argument('--bin', default=str(RACE / 'bin')); o = a.parse_intermixed_args()
    window = [x for x in o.words if '=' not in x]; given = dict(x.split('=', 1) for x in o.words if '=' in x); program = Path(o.bin).resolve() / 'fang-checked'
    if len(window) != 1 or not (Path(window[0]) / 'harness/window.json').exists(): sys.exit('STOP: name one folder with blocks, see research/block-race/blocks/README.md')
    if not program.exists(): sys.exit('STOP: no %s, see build.sh' % program)
    cpus = [int(x) for x in o.cpus.split(',')] if o.cpus else [c for c in race.cores() if c][:6]
    switches = {**race.contestants()['rattlesnake'][1], 'RS_HUGETEXT': '2', 'RS_CHECKED': '2', 'RS_AUDIT': '1', **given}
    race.learned(); race.look(cpus[-1], cpus)
    with tempfile.TemporaryDirectory() as t:
        d, files = race.replay(program, switches, window[0], cpus[-1], cpus, bindir=o.bin, keep=t)
        text = (Path(t) / 'stderr').read_text(errors='replace').splitlines()
    line = next((l for l in text if l.startswith('CEIL ')), None); c = json.loads(line[5:])['checked'] if line else None
    info = json.loads((Path(window[0]) / 'harness/window.json').read_text()); f = RACE / ('results/accounts-%d-%d.json' % (info['parent']['slot'], info['count']))
    same = json.loads(f.read_text()) == files if f.exists() else None # written by race.py, with agave
    if not c or not d['match'] or same is False: print('NOT RIGHT', json.dumps({k: d.get(k) for k in ('rc', 'judge', 'differ', 'err')} | {'accounts': same})[:3000]); sys.exit(1)
    print('right: %d transactions, %d bank hashes%s' % (d['judge']['transactions'], d['judge']['bank_hashes'], '' if same is None else ', and the written accounts are those of agave'))
    for l in c['log'][:6]: print('  ' + l)
    if len(c['log']) > 6: print('  .. %d more' % (len(c['log']) - 6))
    if c['mode']:
        print('checked: %(asked)d codes, %(accepted)d accepted, %(refused)d refused' % c + '; %.1f s of processor time, the longest check %.0f ms' % (c['ms'] / 1e3, c['longest']))
        print("made by Agave's compiler: the code of %(agave)d programs; run by the interpreter: %(interpreter)d" % c)
    else: print('NOT CHECKED (RS_CHECKED=0)')
    if c['same']: print('RS_SAME: programs, dropped programs, bytes, programs with other bytes than at the check, pieces that can be written: %s' % c['same'])
if __name__ == '__main__': main()
