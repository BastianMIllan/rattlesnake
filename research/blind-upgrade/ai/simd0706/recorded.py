#!/usr/bin/env python3
"""recorded.py WINDOW OFF ON : what the feature changes on recorded blocks.

OFF and ON are files that the replay program has written with --record, without and with --activate=Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN.
First OFF is compared with the receipts of the chain (every field but the flags, which only say what was recorded), then every transaction that is
different in ON is shown: its units, its error, and the programs it calls. Needs libzstd.so.1 of the system for packed blocks."""
import ctypes, struct, sys

W, OFF, ON = sys.argv[1:4]
ROW, BANK, RECEIPT = 384, 96, 72
FIELDS = dict(error=(0, 16), fee=(16, 24), payer=(24, 32), units=(32, 36), log=(40, 48), inner=(48, 56), returned=(56, 64), addresses=(64, 72))
ALPHABET = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
idx = open(W + '/slots.idx', 'rb').read()
u32 = lambda b, i: struct.unpack_from('<I', b, i)[0]
u64 = lambda b, i: struct.unpack_from('<Q', b, i)[0]

def b58(b):
    n, s = int.from_bytes(b, 'big'), ''
    while n: n, r = divmod(n, 58); s = ALPHABET[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s

def unpack(d, size):
    z = ctypes.CDLL('libzstd.so.1'); z.ZSTD_decompress.restype = ctypes.c_size_t
    z.ZSTD_decompress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
    out = ctypes.create_string_buffer(size); assert z.ZSTD_decompress(out, size, d, len(d)) == size
    return out.raw

def short(d, p):
    r = s = 0
    while True:
        x = d[p]; p += 1; r |= (x & 127) << s; s += 7
        if x < 128: return r, p

def transaction(d, p):
    """its instructions (program, number of accounts, data), and where it ends"""
    if d[p] == 129:  # version 1: the signatures are behind the message
        signatures, mask = d[p + 1], u32(d, p + 4); ni, n = d[p + 40], d[p + 41]; p += 42
        keys = [d[p + 32 * i:p + 32 * i + 32] for i in range(n)]; p += 32 * n + 4 * bin(mask).count('1')
        heads = [struct.unpack_from('<BBH', d, p + 4 * i) for i in range(ni)]; p += 4 * ni; found = []
        for i, k, m in heads: found.append((b58(keys[i]), k, d[p + k:p + k + m])); p += k + m
        return found, p + 64 * signatures
    n, p = short(d, p); p += 64 * n; v0 = d[p] == 128; p += v0 + 3
    n, p = short(d, p); keys = [d[p + 32 * i:p + 32 * i + 32] for i in range(n)]; p += 32 * n + 32
    n, p = short(d, p); found = []
    for _ in range(n):
        i = d[p]; k, p = short(d, p + 1); p += k; m, p = short(d, p); found.append((b58(keys[i]), k, d[p:p + m])); p += m
    if v0:
        n, p = short(d, p)
        for _ in range(n):
            p += 32
            for _ in range(2): k, p = short(d, p); p += k
    return found, p

def transactions(row):
    with open(W + '/blocks.bin', 'rb') as f: f.seek(u64(row, 24)); d = f.read(u64(row, 32))
    if u32(row, 16) & 2: d = unpack(d, u64(row, 296))
    n = u32(d, 0); p = (4 + 4 * n + 7) // 8 * 8; all = []
    for i in range(n):
        part = d[p:p + u32(d, 4 + 4 * i)]; p += len(part); q = 8
        for _ in range(u64(part, 0)):  # none in headers and footers
            k = u64(part, q + 40); q += 48
            for _ in range(k): t, q = transaction(part, q); all.append(t)
    assert len(all) == u32(row, 48), 'not all transactions were read'
    return all

off, on = open(OFF, 'rb').read(), open(ON, 'rb').read()
assert len(off) == len(on)
rows = [idx[at:at + ROW] for at in range(ROW, len(idx), ROW) if not u32(idx, at + 16) & 1]
blocks = count = 0
while BANK * blocks + RECEIPT * count < len(off): count += u32(rows[blocks], 48); blocks += 1
assert BANK * blocks + RECEIPT * count == len(off)
a, b = off[BANK * blocks:], on[BANK * blocks:]
with open(W + '/receipts.bin', 'rb') as f: chain = f.read(len(a))
receipt = lambda all, i: all[RECEIPT * i:RECEIPT * i + RECEIPT]
differ = lambda x, y: [f for f, (s, e) in FIELDS.items() if x[s:e] != y[s:e]]
print(f'{blocks} blocks, {count} transactions')
print('without the feature, not as on the chain:', sum(bool(differ(receipt(a, i), receipt(chain, i))) for i in range(count)), 'receipts,',
      sum(off[BANK * i:BANK * i + 32] != r[224:256] for i, r in enumerate(rows[:blocks])), 'bank hashes')
other = [u64(rows[i], 0) for i in range(blocks) if off[BANK * i:BANK * i + BANK] != on[BANK * i:BANK * i + BANK]]
print('with the feature, another bank hash than without:', len(other), 'blocks', f'from slot {other[0]} on' if other else '')
first = changed = 0
for row in rows[:blocks]:
    n = u32(row, 48)
    here = [i for i in range(n) if receipt(a, first + i) != receipt(b, first + i)]
    all = transactions(row) if here else []
    for i in here:
        x, y = receipt(a, first + i), receipt(b, first + i); changed += 1
        print(f'\nslot {u64(row, 0)} transaction {i}: units {u32(x, 32)} -> {u32(y, 32)} ({u32(y, 32) - u32(x, 32):+}), error {x[1:1 + x[0]].hex() or "none"} -> '
              f'{y[1:1 + y[0]].hex() or "none"}; different: {", ".join(differ(x, y))}')
        for program, accounts, data in all[i]:
            limit = f', limit of units {u32(data, 1)}' if program.startswith('ComputeBudget') and data[:1] == b'\2' else ''
            print(f'    {program}, {accounts} accounts{limit}')
    first += n
print(f'\n{changed} transactions are different, {count - changed} are the same')
