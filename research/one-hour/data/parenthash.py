#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Is the bank of the snapshot whole? Its hash, computed from its fields, must be the one that it carries.   parenthash.py PARENT_DIR

  bank hash = SHA-256( SHA-256(hash of the parent bank, number of signatures as u64, last blockhash), lattice hash of all accounts )

The lattice hash (2,048 bytes) stands near the end of the bank file; its checksum (BLAKE3 with 32 bytes of output) is part of the archive's name."""
import hashlib, json, struct, sys

import common
import collect
from carlib import b58, unb58

D = sys.argv[1]
p = json.load(open(D + "/parent.json"))
bank = open(D + "/bank-header.bin", "rb").read()
last = json.load(open(D + "/hashes.json"))[-1]["hash"]
# the two fields behind it are options too: a byte 1, then 32 bytes for the block id
lattice = bank[-2081:-33]
assert bank[-2082] == 1 and bank[-33] == 1, "end of the bank file"
checksum = b58(collect.blake3_2048(lattice))
assert checksum == p["lattice_checksum"] == p["archive"].split("-")[2].split(".")[0], "checksum of the lattice hash"
fields = hashlib.sha256(unb58(p["parent_hash"], 32) + struct.pack("<Q", p["signature_count"]) + unb58(last, 32)).digest()
h = b58(hashlib.sha256(fields + lattice).digest())
print("slot", p["slot"], "computed", h, "stored", p["bank_hash"], "EQUAL" if h == p["bank_hash"] else "DIFFERENT")
sys.exit(h != p["bank_hash"])
