#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""hashes.py SLOTS.IDX RECORD : what Agave has written down (--record=RECORD --banks-only) as text, one line for each block: slot, state hash, compute units"""
import sys

LETTERS = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
ROW, BANK = 384, 104


def text(key):
    n, out = int.from_bytes(key, 'big'), ''
    while n:
        n, r = divmod(n, 58)
        out = LETTERS[r] + out
    return '1' * (len(key) - len(key.lstrip(b'\0'))) + out


index, record = (open(f, 'rb').read() for f in sys.argv[1:3])
rows = [index[i:i + ROW] for i in range(ROW, len(index), ROW)]
rows = [r for r in rows if not r[16] & 1]  # without the skipped slots
assert len(record) == BANK * len(rows), 'the record belongs to other blocks'
for i, row in enumerate(rows):
    bank = record[BANK * i:][:BANK]
    print(int.from_bytes(row[:8], 'little'), text(bank[:32]), int.from_bytes(bank[96:], 'little'))
