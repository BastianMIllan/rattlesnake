#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""verify.py TOOL LEDGER [option ...] : lets agave-ledger-tool replay a ledger folder that bin/ledger has made, and compares its own list of bank hashes with the chain

TOOL    agave-ledger-tool from a release of Agave, unchanged
LEDGER  rocksdb/ (the blocks), snapshot-*.tar.zst (the bank and the accounts before them), genesis.bin, slots.idx (what the chain says, ../data/FORMAT.md)
option  more options for `agave-ledger-tool verify`

Ends with 0 only if the tool has replayed every block without an error and each bank hash is that of the chain. The tool needs `ulimit -n 1000000`."""
import json, os, struct, subprocess, sys, tempfile
from pathlib import Path

ROW, DIGITS = 384, '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'


def base58(b):
    n, s = int.from_bytes(b, 'big'), ''
    while n:
        n, r = divmod(n, 58)
        s = DIGITS[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s


if len(sys.argv) < 3 or sys.argv[1].startswith('-'):
    sys.exit(__doc__)
tool, ledger, options = sys.argv[1], Path(sys.argv[2]), sys.argv[3:]
index = (ledger / 'slots.idx').read_bytes()
rows = [index[i:i + ROW] for i in range(ROW, len(index), ROW)]
chain = {struct.unpack_from('<Q', r, 0)[0]: base58(r[224:256]) for r in rows if not struct.unpack_from('<I', r, 16)[0] & 1}  # without skipped slots

print(subprocess.run([tool, '--version'], capture_output=True, text=True, check=True).stdout.strip(), flush=True)
with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR') or ledger) as scratch:
    listing = Path(scratch) / 'bank-hashes.json'
    # the limit is above the number of slots in the snapshot and changes nothing in what is loaded. With it the tool accepts a snapshot whose accounts are not all of the chain
    ended = subprocess.run([tool, '--ledger', str(ledger), 'verify', '--accounts', scratch + '/accounts', '--use-snapshot-archives-at-startup', 'always',
                            '--limit-load-slot-count-from-snapshot', '1000000', '--abort-on-invalid-block', '--record-slots', str(listing)] + options,
                           env=dict({'RUST_LOG': 'error,solana_ledger::blockstore_processor=warn'}, **os.environ)).returncode
    try:
        here = {d['slot']: d['bank_hash'] for d in json.loads(listing.read_text())['bank_hash_details']}
    except (OSError, ValueError):
        here = {}
bad = [s for s in chain if here.get(s) != chain[s]]
if ended or bad or len(here) != len(chain):
    # when the tool stops at an error it writes no list
    why = ' and gave no bank hashes; its last lines above say why' if not here else ', the first missing or different bank hash is that of slot %d' % bad[0] if bad else ''
    sys.exit('WRONG: agave-ledger-tool ended with %d%s' % (ended, why))
print('RIGHT: %d blocks, slots %d to %d, every bank hash is that of the chain' % (len(chain), min(chain), max(chain)))
