#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""errors.py WINDOW CONTESTANT ... : plants one error per run and checks that the run ends with the right complaint. Every field of a receipt, every part of
a block, one lamport in the state of the start, transactions that cannot be charged. ONLY="twice again" in the environment: only these."""
import json, os, re, struct, subprocess, sys
from pathlib import Path

ONLY = os.environ.get('ONLY', '').split()  # these errors only

HERE = Path(__file__).resolve().parent
window = Path(sys.argv[1]).resolve()
rows = [r for r in struct.iter_unpack('<QQIIQQQIIII', b''.join((window / 'slots.idx').read_bytes()[i:i + 72 - 8] for i in range(384, (window / 'slots.idx').stat().st_size, 384)))]
receipts = (window / 'receipts.bin').read_bytes()
# the third block, and in it a transaction that has a log, inner instructions and return data
row = [r for r in rows if not r[2] & 1][2]
slot, first, count = row[0], row[6], row[7]
nothing = bytes.fromhex('e3b0c44298fc1c14')
index = next(i for i in range(5, count) if receipts[(first + i) * 72:][40:48] != nothing and receipts[(first + i) * 72:][48:56] != nothing)
start = [r for r in rows if not r[2] & 1][0][0]
CASES = [(f, r'slot %d transaction %d: %s differs' % (slot, index, f)) for f in ('error', 'fee', 'units', 'payer', 'log', 'inner', 'return', 'addresses')] + [
    ('signature', r'slot %d: .*(SignatureFailure|chain of hashes)' % slot), ('transaction', r'slot %d: .*SignatureFailure' % slot),
    ('entry', r'slot %d: .*chain of hashes' % slot), ('hashes', r'slot %d: .*one hash' % slot), ('order', r'slot %d: .*chain of hashes' % slot), ('tick', r'slot %d: .*chain of hashes.* last tick' % slot),
    ('notick', r'slot %d: ' % slot), ('header', r'slot %d: .*parent' % slot), ('certificate', r'slot %d: marker' % slot),
    ('clock', r'slot %d: bank hash' % slot), ('bankhash', r'slot %d: bank hash' % slot), ('account', r'slot %d: bank hash' % start),
    # a transaction that cannot be charged: the block is invalid. A nonce has changed when it is used for the second time. The payer may have an earlier transaction
    ('twice', r'slot %d: .*AlreadyProcessed' % slot), ('nonce', r'slot %d: .*BlockhashNotFound' % slot), ('again', r'slot %d: .*AlreadyProcessed' % slot),
    ('poor', r'slot \d+: .*InsufficientFundsForFee'), ('gone', r'slot \d+: .*InvalidAccountForFee'), ('foreign', r'slot \d+: .*InvalidAccountForFee'),
    ('table', r'slot \d+: .*AddressLookupTableNotFound')]
BY_INDEX = ('twice', 'nonce', 'again', 'poor', 'gone', 'foreign', 'table')
bad = 0
for spec in sys.argv[2:]:
    for what, want in [c for c in CASES if not ONLY or c[0] in ONLY]:
        n = index if CASES.index((what, want)) < 8 or what in BY_INDEX else 0
        p = subprocess.run([sys.executable, str(HERE / 'race.py'), str(window), spec, '--rounds=1', '--slots=8', '--plant=%s:%d:%d' % (what, slot, n), '--json', '--out=/dev/null'],
                           capture_output=True, text=True)
        z = json.loads(p.stdout)
        ok = z['rc'] == 1 and z['wrong'] is not None and re.match(want, z['wrong']) is not None
        bad += not ok
        print('%-4s %-18s %-12s rc %s %s' % ('ok' if ok else 'BAD', spec, what, z['rc'], (z['wrong'] or str(z.get('text')))[:230]), flush=True)
print('%d errors planted, %d not found as they should' % (len(ONLY or CASES) * len(sys.argv[2:]), bad))
sys.exit(bad > 0)
