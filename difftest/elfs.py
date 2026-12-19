#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Inputs for the ELF side of the differential test.

  elfs.py pack out.bin FILE...             the files, as `len: u64, bytes` each
  elfs.py mutate out.bin SEED N FILE...    N damaged copies of each file: header fields, section
                                           and program headers, relocations, symbols, strings
  elfs.py names out.txt FILE...            the file names, one a line, in pack order
"""
import random
import struct
import sys


def pack(paths):
    out = bytearray()
    for p in paths:
        b = open(p, "rb").read()
        out += struct.pack("<Q", len(b)) + b
    return out


def structure(b):
    """Byte ranges worth damaging: the header, the two header tables, and the sections that
    hold the dynamic table, relocations, symbols and strings, and the text."""
    spans = [(0, 64, 3)]
    if len(b) < 64:
        return spans
    phoff, shoff = struct.unpack_from("<QQ", b, 32)
    phnum, shnum = struct.unpack_from("<HH", b, 56)[0], struct.unpack_from("<H", b, 60)[0]
    if phoff + 56 * phnum <= len(b):
        spans.append((phoff, phoff + 56 * phnum, 2))
    if shoff + 64 * shnum <= len(b):
        spans.append((shoff, shoff + 64 * shnum, 3))
        for k in range(shnum):
            at = shoff + 64 * k
            kind = struct.unpack_from("<I", b, at + 4)[0]
            off, size = struct.unpack_from("<QQ", b, at + 24)
            if kind in (2, 3, 6, 9, 11) and off + size <= len(b) and size:
                spans.append((off, off + size, 2))
            elif kind == 1 and off + size <= len(b) and size:
                spans.append((off, off + size, 1))
    return spans


INTERESTING = [0, 1, 2, 3, 7, 8, 15, 16, 24, 56, 63, 64, 0x7f, 0x80, 0xff, 0x100, 0x1000,
               0x7fff_ffff, 0x8000_0000, 0xffff_ffff, 0x1_0000_0000, 2**63, 2**64 - 1, 2**64 - 8]


def mutate(rng, b):
    b = bytearray(b)
    spans = structure(b)
    weights = [w for (_, _, w) in spans]
    for _ in range(1 + (rng.random() < 0.3) + (rng.random() < 0.1)):
        start, end, _ = rng.choices(spans, weights)[0]
        end = min(end, len(b))
        if end <= start:
            continue
        at = rng.randrange(start, end)
        how = rng.randrange(6)
        if how == 0:
            b[at] = rng.randrange(256)
        elif how == 1:
            b[at] ^= 1 << rng.randrange(8)
        elif how in (2, 3):
            # A whole aligned field of 2, 4 or 8 bytes.
            size = rng.choice([2, 4, 8])
            at -= (at - start) % size
            if at + size <= len(b):
                v = rng.choice(INTERESTING) if how == 2 else int.from_bytes(b[at:at + size], "little") + rng.choice([-16, -8, -1, 1, 8, 16])
                b[at:at + size] = (v % 2 ** (8 * size)).to_bytes(size, "little")
        elif how == 4:
            n = min(8, len(b) - at)
            b[at:at + n] = bytes(n)
        else:
            if rng.random() < 0.2:
                del b[rng.randrange(len(b)):]
                spans = [(s, min(e, len(b)), w) for (s, e, w) in spans]
            else:
                b[at] = rng.randrange(256)
    return bytes(b)


def main():
    cmd = sys.argv[1]
    if cmd == "pack":
        open(sys.argv[2], "wb").write(pack(sys.argv[3:]))
    elif cmd == "names":
        open(sys.argv[2], "w").write("\n".join(sys.argv[3:]) + "\n")
    elif cmd == "mutate":
        rng = random.Random(int(sys.argv[3]))
        n = int(sys.argv[4])
        out = bytearray()
        for p in sys.argv[5:]:
            b = open(p, "rb").read()
            for _ in range(n):
                m = mutate(rng, b)
                out += struct.pack("<Q", len(m)) + m
        open(sys.argv[2], "wb").write(out)
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main()
