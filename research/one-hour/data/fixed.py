#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Accounts that a bank may read or write although no transaction of the hour names them, with the reason (see FORMAT.md).

  fixed.py PARENT_DIR EPOCH OUT      writes json {address: reasons}"""
import json, sys

import common
import collect as C
from carlib import b58, unb58

A, E = sys.argv[1], int(sys.argv[2])
f = {}


def add(keys, why):
    for a in keys:
        unb58(a, 32)
        f[a] = f.get(a, 0) | why


add(json.load(open(C.HERE / "features.json")), 16)
add([C.RENT, C.CLOCK, C.GENESISCERT, C.REWARDSTATE, C.ALPENCLOCK] + C.PARENT_SYSVARS + C.OTHER_SYSVARS, 8)
add(
    [
        "11111111111111111111111111111111",
        "NativeLoader1111111111111111111111111111111",
        "BPFLoader1111111111111111111111111111111111",
        "BPFLoader2111111111111111111111111111111111",
        "BPFLoaderUpgradeab1e11111111111111111111111",
        "LoaderV411111111111111111111111111111111111",
        "Vote111111111111111111111111111111111111111",
        "Stake11111111111111111111111111111111111111",
        "StakeConfig11111111111111111111111111111111",
        "Config1111111111111111111111111111111111111",
        "ComputeBudget111111111111111111111111111111",
        "AddressLookupTab1e1111111111111111111111111",
        "ZkTokenProof1111111111111111111111111111111",
        "ZkE1Gama1Proof11111111111111111111111111111",
        "Ed25519SigVerify111111111111111111111111111",
        "KeccakSecp256k11111111111111111111111111111",
        "Secp256r1SigVerify1111111111111111111111111",
        "Feature111111111111111111111111111111111111",
        "Sysvar1111111111111111111111111111111111111",
        "Sysvar1nstructions1111111111111111111111111",
        "1nc1nerator11111111111111111111111111111111",
        "S1ashing11111111111111111111111111111111111",
        "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
        "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
        "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
        "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr",
        "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo",
    ],
    8,
)
P = json.load(open(A + "/parent.json"))["slot"]
m, q, stakes = C.manifest(open(A + "/bank-header.bin", "rb").read(), P)
for e, rows in stakes.items():
    add([b58(r[1]) for r in rows], 32 if e == E else 64)
    add([b58(r[2]) for r in rows] + [b58(r[3]) for r in rows], 64)
json.dump(f, open(sys.argv[3], "w"))
print("fixed accounts", len(f), {e: len(v) for e, v in stakes.items()})
