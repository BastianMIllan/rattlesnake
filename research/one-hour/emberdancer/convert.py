#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""convert.py WINDOW EMBERDANCER OUT [N] [--shreds]
Turns a window of blocks (slots.idx, blocks.bin, accounts.idx, accounts.bin, parent/, window.json) into the input of Emberdancer's own replay test,
src/app/firedancer-dev/tests/test_replay_multitile.c. EMBERDANCER is its source tree (for the list of features that it knows). N: only the first N blocks.
Python only, no packages, no network; it needs libzstd.so.1. It writes to OUT:

  accts.bin         every account of the window as it was before the first block
  bank.pb           the bank in front of the first block (protobuf, as in the test's own captures)
  bls.bin           vote key and BLS key of every validator of the epoch
  index.bin         one row per block: slot, transactions, ids
  shreds-SLOT.bin   with --shreds: the data shreds of a block, for a run that has all blocks in memory before the clock starts

The window holds the bytes of a block, not its shreds. So the bytes of each batch of entries are cut again as a leader cuts them: sets of 32 data shreds with
963 bytes each, 899 in the last set of a block, which has a second signature. The signatures of the shreds are zero; the test does not look at them."""
import ctypes, json, struct, sys
from pathlib import Path

LETTERS = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
SET, FULL, LAST = 32, 963, 899


def base58(text):
    n = 0
    for c in text:
        n = n * 58 + LETTERS.index(c)
    return n.to_bytes(32, 'big')


VOTE, FEATURE = base58('Vote111111111111111111111111111111111111111'), base58('Feature111111111111111111111111111111111111')

zstd = ctypes.CDLL('libzstd.so.1')
zstd.ZSTD_decompress.restype = ctypes.c_size_t
zstd.ZSTD_decompress.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]


def unpack(packed, size):
    out = ctypes.create_string_buffer(size)
    assert zstd.ZSTD_decompress(out, size, packed, len(packed)) == size
    return out.raw


# protobuf: fields that are zero are left out
def varint(n):
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def number(field, n):
    return varint(field << 3) + varint(n) if n else b''


def double(field, x):
    return varint(field << 3 | 1) + struct.pack('<d', x) if x else b''


def message(field, content):
    return varint(field << 3 | 2) + varint(len(content)) + bytes(content)


def parent_bank(b, slot):
    """the fields of the bank from the head of the snapshot (Agave 4.5)"""
    at = 0

    def read(form):
        nonlocal at
        x = struct.unpack_from('<' + form, b, at)
        at += struct.calcsize('<' + form)
        return x

    def zeros(n):
        assert read('%ds' % n)[0] == bytes(n), 'unknown field before byte %d' % at
    _, has, tip, n = read('QB32sQ')
    assert has == 1 and n == 301
    queue = sorted((read('32sQQQ') for _ in range(n)), key=lambda r: r[2])
    assert read('QQ') == (300, 0) and queue[-1][0] == tip
    bank_hash, _, _, forks = read('32s32sQQ')
    for _ in range(forks):
        read('QQ')
    _, _, signatures, capitalization, _, _ = read('QQQQQB')
    _, ns_per_slot, _, _, _, s, _, height, _ = read('Q16sqdQQQQ32s')
    assert s == slot
    zeros(16)
    fee = read('QQQQB')
    zeros(74)
    read('QQ?QQ')
    inflation = read('6d')
    zeros(72)
    read('?')
    zeros(16)
    assert read('Q') == (slot,)
    zeros(64)
    read('5Q')
    zeros(16)
    lamports_per_signature, = read('Q')
    zeros(2)
    stakes = {}
    for _ in range(read('Q')[0]):
        epoch, _ = read('QI')
        rows = []
        for _ in range(read('Q')[0]):
            key, stake, _, size = read('32sQQQ')
            data, owner, _, _ = read('%ds32s?Q' % size)
            assert owner == VOTE and data[:4] == b'\3\0\0\0'
            rows.append((key, stake, data))
        zeros(16)
        read('Q')
        zeros(8)
        total, nodes = read('QQ')
        assert total == sum(r[1] for r in rows)
        for _ in range(nodes):
            _, n = read('32sQ')
            at += 32 * n + 8
        n, = read('Q')
        at += 64 * n
        stakes[epoch] = rows
    one, lattice, two, _ = read('B2048sB32s')
    assert one == two == 1 and at == len(b)
    return dict(queue=[(r[0], r[1]) for r in queue], bank_hash=bank_hash, signatures=signatures, capitalization=capitalization, ns_per_slot=ns_per_slot, height=height, fee=fee,
                inflation=inflation, lamports_per_signature=lamports_per_signature, stakes=stakes, lattice=lattice)


def vote_account(key, stake, d, credits):
    """a vote account of the epoch, and its BLS key. The collectors are named only if they are not the default ones, as in the test's own captures."""
    u64 = lambda i: struct.unpack_from('<Q', d, i)[0]
    node, inflation_collector, block_collector = d[4:36], d[68:100], d[100:132]
    commission, block_commission, pending = struct.unpack_from('<HHQ', d, 132)
    bls = d[145:193] if d[144] else None
    i = 193 if d[144] else 145
    i += 8 + 13 * u64(i)       # votes
    i += 9 if d[i] else 1      # root slot
    i += 8 + 40 * u64(i)       # authorized voters
    out = message(1, key) + message(2, node) + number(3, stake) + number(4, commission)
    if credits:
        for k in range(u64(i)):
            epoch, now, before = struct.unpack_from('<QQQ', d, i + 8 + 24 * k)
            out += message(5, number(1, epoch) + number(2, now) + number(3, before))
    out += number(6, 2)
    if inflation_collector != key:
        out += message(7, inflation_collector)
    if block_collector != node:
        out += message(8, block_collector)
    return out + number(9, block_commission) + number(10, pending), bls


def batches(block):
    n, = struct.unpack_from('<I', block)
    at = (4 + 4 * n + 7) // 8 * 8
    for size in struct.unpack_from('<%dI' % n, block, 4):
        yield block[at:at + size]
        at += size
    assert at == len(block)


def shreds(block, slot, parent, version):
    out, index, parts = bytearray(), 0, list(batches(block))
    for k, part in enumerate(parts):
        at, end = 0, False
        while not end:
            last_part = k == len(parts) - 1
            last = last_part and len(part) - at <= SET * LAST
            room = LAST if last else FULL
            take = part[at:at + SET * room]
            at += len(take)
            end = at == len(part)
            for i in range(SET):
                data = take[i * room:(i + 1) * room]
                flags = (0xC0 if last_part else 0x40) if end and i == SET - 1 else 0
                shred = bytes(64) + bytes([0xB6 if last else 0x96]) + struct.pack('<QIHIHBH', slot, index, version, index // SET * SET, slot - parent, flags, 88 + len(data)) + data
                out += struct.pack('<H', 1203) + shred.ljust(1203, b'\0')
                index += 1
    return bytes(out)


def main():
    words = [w for w in sys.argv[1:] if w != '--shreds']
    window, ember, out = map(Path, words[:3])
    most, cut = int(words[3]) if len(words) > 3 else 1 << 60, '--shreds' in sys.argv
    out.mkdir(parents=True, exist_ok=True)
    about = json.loads((window / 'window.json').read_text())
    slot, epoch = about['parent']['slot'], about['parent']['epoch']
    bank = parent_bank((window / 'parent/bank-header.bin').read_bytes(), slot)
    assert bank['bank_hash'] == base58(about['parent']['bank_hash'])

    known = {base58(x['pubkey']): x for x in json.loads((ember / 'src/flamenco/features/feature_map.json').read_text())}
    active, unknown, size = [], 0, 0
    index = (window / 'accounts.idx').read_bytes()
    with open(window / 'accounts.bin', 'rb') as data, open(out / 'accts.bin', 'wb') as f:
        for i in range(0, len(index), 104):
            key, owner, lamports, _, at, length, executable, present = struct.unpack_from('<32s32sQQQIBB', index, i)
            if not present:
                continue
            data.seek(at)
            content = data.read(length)
            assert len(content) == length
            f.write(key + owner + struct.pack('<QQQ', lamports, executable, length) + content)
            size += 88 + length
            if owner == FEATURE and length >= 9 and content[0] == 1:  # an active feature
                if known.get(key, {}).get('implemented'):
                    active.append(key)
                else:
                    unknown += 1

    now = [vote_account(*r, True) for r in bank['stakes'][epoch + 1]]
    before = [vote_account(*r, False) for r in bank['stakes'][epoch]]
    (out / 'bls.bin').write_bytes(b''.join(key + bytes(40) + (bls or bytes(48)) + b'\0' for (key, _, _), (_, bls) in zip(bank['stakes'][epoch], before)))

    rows, table, done, transactions = (window / 'slots.idx').read_bytes(), b'', 0, 0
    with open(window / 'blocks.bin', 'rb') as blocks:
        for i in range(384, len(rows), 384):
            r = rows[i:i + 384]
            s, parent, flags, _, at, length, _, count = struct.unpack_from('<QQIIQQQI', r)
            if flags & 1:  # skipped
                continue
            if done == most:
                break
            block_id, parent_id, block_hash = r[160:192], r[192:224], r[256:288]
            if not done:
                height, = struct.unpack_from('<Q', r, 72)
                assert height == bank['height'] + 1
                (out / 'bank.pb').write_bytes(
                    b''.join(message(1, message(1, h) + number(2, x)) for h, x in bank['queue']) + number(2, bank['lamports_per_signature'])
                    + message(3, b''.join(number(k + 1, x) for k, x in enumerate(bank['fee']))) + number(4, s) + number(5, parent) + number(6, bank['capitalization'])
                    + message(7, bank['ns_per_slot']) + message(8, b''.join(double(k + 1, x) for k, x in enumerate(bank['inflation'][:5]))) + number(9, height)
                    + message(10, block_hash) + message(11, bank['bank_hash']) + message(12, bank['lattice']) + number(13, bank['signatures'])
                    + message(16, message(1, b''.join(sorted(k[:8] for k in active)))) + b''.join(message(17, x) for x, _ in now) + b''.join(message(18, x) for x, _ in before))
            table += struct.pack('<QQQ', s, size, count) + block_id + parent_id + struct.pack('<Q', parent)
            if cut:
                blocks.seek(at)
                block = blocks.read(length)
                if flags & 2:
                    block = unpack(block, struct.unpack_from('<Q', r, 296)[0])
                (out / ('shreds-%d.bin' % s)).write_bytes(shreds(block, s, parent, about['shred_version']))
            done += 1
            transactions += count
    (out / 'index.bin').write_bytes(table)
    print('%d blocks, %d transactions, %.0f MB of accounts, %d active features, %d more that Emberdancer does not know, %d validators'
          % (done, transactions, size / 1e6, len(active), unknown, len(before)))


if __name__ == '__main__':
    main()
