#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Inputs for lean-svm's Counter and Vault, as its own LiteSVM tests send them, plus broken ones.

  lean_inputs.py counter|vault N SEED out.bin [one-region]

Counter: one account owned by the program, 8 bytes of count; instruction 0 init, 1 increment,
2 + u64 add, 3 reset (the account must sign). Vault: the authority (signer), the vault (owned by
the program, holding the authority's key) and a destination; the data is the u64 to move.
About 70% of the cases are well-formed; the rest break one rule. `one-region` is as in
../difftest/inputs.py.
"""
import os
import random
import struct
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "difftest"))
from inputs import Account, SYSTEM, case, key, one_region, serialize  # noqa: E402


def counter_case(rng, pid):
    count = rng.choice([0, 1, 41, 999, 2**64 - 1, 2**63, rng.randrange(2**64)])
    acc = Account(key(rng), pid, 1_000_000, struct.pack("<Q", count), signer=rng.random() < 0.3)
    op = rng.choice([0, 1, 1, 2, 2, 3])
    data = bytes([op])
    if op == 2:
        data += struct.pack("<Q", rng.choice([41, 1, 0, 2**64 - 1, rng.randrange(2**64), rng.randrange(1000)]))
    if rng.random() < 0.3:
        broken = rng.randrange(5)
        if broken == 0:
            acc.owner = key(rng)
        elif broken == 1:
            acc.data = acc.data[:rng.randrange(8)]
        elif broken == 2:
            data = data[:rng.randrange(len(data) + 1)]
        elif broken == 3:
            data = bytes([rng.randrange(4, 256)]) + data[1:]
        else:
            acc.writable = False
    return [acc], data


def vault_case(rng, pid):
    auth = Account(key(rng), SYSTEM, 1_000_000_000, b"", signer=True, writable=False)
    have = rng.choice([10_000_000, 1_000_000, rng.randrange(2**40)])
    vault = Account(key(rng), pid, have, auth.key)
    dest = Account(key(rng), SYSTEM, rng.choice([2_000_000, 0, rng.randrange(2**40)]), b"")
    amount = rng.choice([3_500_000, 1, have, have + 1, rng.randrange(have + 2)])
    accounts = [auth, vault, dest]
    data = struct.pack("<Q", amount)
    if rng.random() < 0.3:
        broken = rng.randrange(6)
        if broken == 0:
            auth.signer = False
        elif broken == 1:
            vault.data = key(rng)
        elif broken == 2:
            vault.owner = key(rng)
        elif broken == 3:
            accounts = [auth, vault, vault]
        elif broken == 4:
            accounts = accounts[:rng.randrange(3)]
        else:
            data = data[:rng.randrange(8)]
    return accounts, data


def main():
    which, n, seed, path = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    rng = random.Random(seed)
    make = {"counter": counter_case, "vault": vault_case}[which]
    out = bytearray()
    for _ in range(n):
        pid = key(rng)
        accounts, data = make(rng, pid)
        data_at, regions = serialize(accounts, data, pid)
        out += case(200_000, 32 * 1024, data_at, one_region(regions) if sys.argv[5:] else regions)
    open(path, "wb").write(out)


main()
