# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# whotx.py WINDOW NUMBER... : the signature, the programs and the accounts of recorded transactions (number = place in the record)
import sys, struct; sys.argv, W, nums = sys.argv[:1], sys.argv[1], sorted(map(int, sys.argv[2:]))
from lab import unpack, split
A = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def b58(b):
    n, s = int.from_bytes(b, 'big'), ''
    while n: n, r = divmod(n, 58); s = A[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s
idx = open(W + '/slots.idx', 'rb').read(); import mmap; f = open(W + '/blocks.bin', 'rb'); blocks = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ); base = None
def short(b, at):
    n = s = 0
    while True:
        c = b[at]; at += 1; n |= (c & 127) << s; s += 7
        if c < 128: return n, at
def tx(b, at):       # a legacy or v0 transaction: where it ends, its signature, keys, instructions
    if b[at] == 0x81:      # version 1, SIMD-0385: the signatures stand at the end
        ns, mask, ni, nk = b[at + 1], struct.unpack_from("<I", b, at + 4)[0], b[at + 40], b[at + 41]; at += 42; ks = [b58(b[at + 32 * i:at + 32 * i + 32]) for i in range(nk)]; at += 32 * nk + 4 * bin(mask).count("1")
        heads = [struct.unpack_from("<BBH", b, at + 4 * i) for i in range(ni)]; at += 4 * ni; ins = []
        for p, na, nd in heads: ins.append((p, b[at:at + na], b[at + na:at + na + nd])); at += na + nd
        return at + 64 * ns, b58(b[at:at + 64]), ks, ins
    ns, at = short(b, at); sig = b[at:at + 64]; at += 64 * ns; v = b[at] >= 128; at += v; at += 3; nk, at = short(b, at); ks = [b58(b[at + 32 * i:at + 32 * i + 32]) for i in range(nk)]; at += 32 * nk + 32; ni, at = short(b, at); ins = []
    for _ in range(ni):
        p = b[at]; na, at = short(b, at + 1); a = b[at:at + na]; at += na; nd, at = short(b, at); ins.append((p, a, b[at:at + nd])); at += nd
    if v:
        nl, at = short(b, at)
        for _ in range(nl): at += 32; n, at = short(b, at); at += n; n, at = short(b, at); at += n
    return at, b58(sig), ks, ins
for i in range(1, len(idx) // 384):
    r = idx[i * 384:(i + 1) * 384]
    if r[16] & 1: continue
    slot, first, n = struct.unpack_from('<Q', r, 0)[0], struct.unpack_from('<Q', r, 40)[0], struct.unpack_from('<I', r, 48)[0]; base = first if base is None else base; here = [x for x in nums if first - base <= x < first - base + n]
    if not here: continue
    k = first - base
    for part in split(unpack(r, blocks))[1:-2]:
        at = 8
        for _ in range(struct.unpack_from('<Q', part, 0)[0]):
            m = struct.unpack_from('<Q', part, at + 40)[0]; at += 48
            for _ in range(m):
                end, sig, ks, ins = tx(part, at); at = end
                if k in here: print(k, 'slot', slot, sig); print('   programs', [ks[p] if p < len(ks) else '?' for p, _, _ in ins]); print('   reads the block hashes:', [k for k in ks if k in ('SysvarS1otHashes111111111111111111111111111', 'SysvarRecentB1ockHashes11111111111111111111', 'SysvarS1otHistory11111111111111111111111111')])
                k += 1
