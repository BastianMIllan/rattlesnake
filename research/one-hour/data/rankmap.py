#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Fetches the published rank map of an epoch (it holds the BLS keys of the validators) and keeps it only if it names the validators of the
snapshot with the same stakes.   rankmap.py WINDOW EPOCH"""
import sys
from pathlib import Path

from common import BLOCKS, request
import collect

E = int(sys.argv[2])
_, b = request(BLOCKS, "/%d/mainnet-rank-map-%d.json" % (E, E))
collect.rank_map(Path(sys.argv[1]), E, b)
print("rank map of epoch", E, len(b), "bytes, names the validators of the snapshot")
