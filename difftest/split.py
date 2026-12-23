#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Splits the input of generated cases into several regions, as Agave splits a program's input.

  split.py cases.bin out.bin SEED

Agave maps each account's data as a region of its own, writable or not, with the addresses for its
growth left empty behind it, and what lies between two accounts as a writable region. Here the
input of each case (its last region) is cut at up to five random places. A piece is read-only in
three of ten cases, and in three of ten it loses bytes at its end, up to all of them, so that a gap
follows. No two regions start at the same address.
"""
import random
import struct
import sys


def main():
    cases, out, seed = sys.argv[1:4]
    data, rng = open(cases, "rb").read(), random.Random(int(seed))
    u64 = struct.Struct("<Q").unpack_from
    at, made = 0, bytearray()
    while at < len(data):
        start = at
        at += 8 + u64(data, at)[0]  # the program
        at += 8 + 8 * 11  # budget and registers
        count_at, count = at, u64(data, at)[0]
        at += 8
        for _ in range(count - 1):
            at += 24 + u64(data, at + 16)[0]
        base, writable, size = struct.unpack_from("<QQQ", data, at)
        head, rest = data[count_at + 8:at], at + 24 + size
        body = data[at + 24:rest]
        at = rest + 8 + 16 * u64(data, rest)[0]  # the functions
        cuts = sorted({0} | {rng.randrange(size) for _ in range(rng.randrange(6))}) if size else [0]
        made += data[start:count_at] + struct.pack("<Q", count - 1 + len(cuts)) + head
        for a, b in zip(cuts, cuts[1:] + [size]):
            if len(cuts) > 1:
                writable = rng.random() < 0.7
                if rng.random() < 0.3:
                    b = rng.randrange(a, b + 1)
            made += struct.pack("<QQQ", base + a, writable, b - a) + body[a:b]
        made += data[rest:at]
    open(out, "wb").write(made)


if __name__ == "__main__":
    main()
