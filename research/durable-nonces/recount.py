#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""The same count with a reader of its own:  recount.py WINDOW LIST.tsv [PROCESSES]
Reads every block of a window (../one-hour/data/FORMAT.md) and compares each transaction that begins with AdvanceNonceAccount with its line in the
list that count/ made: 15 columns, the age of the nonce and the height. Needs libzstd.so.1."""
import ctypes, hashlib, json, mmap, struct, sys
from collections import Counter
from multiprocessing import Pool

Z = ctypes.CDLL("libzstd.so.1")
Z.ZSTD_decompress.restype = ctypes.c_size_t
Z.ZSTD_decompress.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
DIGITS = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
at = struct.unpack_from


def b58(b):
    n, s = int.from_bytes(b, "big"), ""
    while n:
        n, r = divmod(n, 58)
        s = DIGITS[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def unb58(s):
    n = 0
    for c in s:
        n = n * 58 + DIGITS.index(c)
    return n.to_bytes(32, "big")


def short(b, p):
    "a length in one to three bytes"
    n = shift = 0
    while True:
        n |= (b[p] & 127) << shift
        p, shift = p + 1, shift + 7
        if b[p - 1] < 128:
            return n, p


def transaction(b, p):
    "end, version, first signature, signers, place of the addresses, how many, blockhash, first instruction (program, accounts, data)"
    first = None
    if b[p] == 0x81:
        signers, mask, blockhash, instructions, n = b[p + 1], at("<I", b, p + 4)[0], b[p + 8 : p + 40], b[p + 40], b[p + 41]
        keys = p + 42
        q = keys + 32 * n + 4 * bin(mask).count("1")
        heads = [at("<BBH", b, q + 4 * i) for i in range(instructions)]
        q += 4 * instructions
        for program, a, d in heads:
            first = first or (program, b[q : q + a], b[q + a : q + a + d])
            q += a + d
        return q + 64 * signers, "1", b[q : q + 64], signers, keys, n, blockhash, first
    signers, q = short(b, p)
    signature, q, version = b[q : q + 64], q + 64 * signers, "legacy"
    if b[q] & 128:
        assert b[q] == 128
        version, q = "0", q + 1
    assert b[q] == signers
    n, keys = short(b, q + 3)
    q = keys + 32 * n
    blockhash = b[q : q + 32]
    instructions, q = short(b, q + 32)
    for _ in range(instructions):
        program = b[q]
        a, q = short(b, q + 1)
        accounts = b[q : q + a]
        d, q = short(b, q + a)
        first, q = first or (program, accounts, b[q : q + d]), q + d
    if version == "0":
        tables, q = short(b, q)
        for _ in range(tables):
            w, q = short(b, q + 32)
            r, q = short(b, q + w)
            q += r
    return q, version, signature, signers, keys, n, blockhash, first


def view(name):
    with open(name, "rb") as f:
        return mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)


def start(window, name):
    global rows, height, written, blocks, receipts, lines
    index, blocks, receipts, lines = (view(n) for n in (window + "/slots.idx", window + "/blocks.bin", window + "/receipts.bin", name))
    rows = [index[i : i + 384] for i in range(0, len(index), 384)]
    nonce = lambda h: hashlib.sha256(b"DURABLE_NONCE" + h).digest()
    old = [unb58(x["hash"]) for x in json.load(open(window + "/parent/hashes.json"))]
    assert old[-1] == rows[0][256:288]
    top = at("<Q", rows[0], 72)[0]
    height = {h: top - len(old) + 1 + i for i, h in enumerate(old)}  # blockhash -> height of its block
    for r in rows[1:]:
        if not at("<I", r, 16)[0] & 1:
            height[r[256:288]] = at("<Q", r, 72)[0]
    written = {nonce(h): n + 1 for h, n in height.items()}  # nonce value -> height of the block that writes it


def find(slot):
    lo, hi = 0, len(lines)
    while lo < hi:
        s = lines.rfind(b"\n", 0, (lo + hi) // 2) + 1
        if int(lines[s : lines.find(b"\t", s)]) < slot:
            lo = lines.find(b"\n", s) + 1
        else:
            hi = s
    return lo


def part(numbers):
    c, place = Counter(), None
    for r in (rows[i] for i in numbers):
        slot, flags, components, begin, packed, record, count, entries, failed, h, time, size = *at("<Q", r)[:1], *at("<II", r, 16), *at("<QQQ", r, 24), *at("<III", r, 48), *at("<Qq", r, 72), *at("<Q", r, 296)
        if flags & 1:
            continue
        place = find(slot) if place is None else place
        out, d = ctypes.create_string_buffer(size), blocks[begin : begin + packed]
        assert Z.ZSTD_decompress(out, size, d, packed) == size
        b, mine, n, bad = out.raw, [], 0, 0
        assert at("<I", b)[0] == components
        p = (4 + 4 * components + 7) & ~7
        for length in at(f"<{components}I", b, 4):
            end, batch, q = p + length, at("<Q", b, p)[0], p + 8
            for _ in range(batch):
                many, q = at("<Q", b, q + 40)[0], q + 48
                for _ in range(many):
                    q, version, signature, signers, keys, total, blockhash, first = transaction(b, q)
                    e = receipts[72 * (record + n) : 72 * (record + n) + 36]
                    bad += e[0] != 0
                    key = lambda i: b[keys + 32 * i : keys + 32 * i + 32]
                    recent = str(h - height[blockhash]) if height.get(blockhash, h) < h else "-"
                    if first and first[0] < total and first[2][:4] == b"\4\0\0\0" and key(first[0]) == bytes(32):
                        kind = str(at("<I", e, 1)[0]) if e[0] else "-"
                        age = str(h - written[blockhash]) if blockhash in written else "-"
                        mine.append([str(slot), str(n), str(record + n), str(time), b58(signature), version, str(signers), b58(key(0)), b58(key(first[1][0])), b58(key(first[1][2])), recent, kind, str(e[5]) if kind == "8" else "-", str(at("<Q", e, 16)[0]), str(at("<I", e, 32)[0]), age, str(h)])
                        c["needed the nonce"] += recent == "-"
                        c["at most 150 blocks old"] += recent == "-" and age != "-" and int(age) <= 150
                    elif recent == "-" or int(recent) > 151:
                        c["OTHERS WITHOUT A RECENT BLOCKHASH"] += 1
                    n += 1
            assert not batch or q == end
            p = end
        assert p == size and (n, bad) == (count, failed)
        theirs = []
        while lines[place : place + 11].split(b"\t")[0] == str(slot).encode():
            end = lines.find(b"\n", place)
            f = lines[place:end].decode().split("\t")
            theirs.append(f[:15] + f[19:21])
            place = end + 1
        c.update({"blocks": 1, "transactions": n, "first instruction advances a nonce": len(mine), "blocks that agree with the list": mine == theirs})
    return c


if __name__ == "__main__":
    window, name, processes = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 8
    start(window, name)
    with Pool(processes, start, (window, name)) as pool:
        total = sum(pool.imap(part, [range(i, min(i + 64, len(rows))) for i in range(1, len(rows), 64)]), Counter())
    total["lines in the list"] = sum(1 for _ in open(name))
    print(f"{window}: " + ", ".join(f"{v} {k}" for k, v in total.items()))
    sys.exit(total["blocks"] != total["blocks that agree with the list"] or total["lines in the list"] != total["first instruction advances a nonce"])
