# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""SIMD-0772's rule once more, in plain Python, to have right answers that do not come from the proved program.

`verify` is a function (key, message, signature, context) -> bool from another implementation of ML-DSA-44."""
import struct

CONTEXT = b"ALPENGLOW_PQF"


class Malformed(Exception):
    pass


class Bytes:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, count):
        if len(self.data) - self.at < count:
            raise Malformed
        self.at += count
        return self.data[self.at - count:self.at]

    def number(self, size):
        return int.from_bytes(self.take(size), "little")

    def many(self, item):
        return [item() for _ in range(self.number(4))]


def read(data):
    b = Bytes(data)
    account = lambda: (b.take(32), b.number(8), b.take(1312))
    vote = lambda: (b.number(4), b.take(2420))
    block = lambda: (b.number(8), b.take(32), b.many(vote))
    epoch = lambda: (b.many(account), b.many(block))
    if b.take(8) != b"PQFINAL1":
        raise Malformed
    out = b.number(8), b.many(account), b.many(epoch)
    if b.at != len(data):
        raise Malformed
    return out


def well_formed(record):
    addresses = [address for address, _, _ in record]
    return len(set(addresses)) == len(addresses) and sum(stake for _, stake, _ in record) > 0


def direct(now, after, slot, block_id, votes, verify):
    in_next = {address for address, _, _ in after}
    signed = set()
    for place, signature in votes:
        if place < len(now):
            address, _, key = now[place]
            if address in in_next and verify(key, struct.pack("<Q", slot) + block_id, signature, CONTEXT):
                signed.add(address)
    return all(5 * sum(s for a, s, _ in r if a in signed) >= 3 * sum(s for _, s, _ in r) for r in (now, after))


def run(data, verify):
    """The status and the lines that the program has to give for this input."""
    try:
        epoch, now, shown = read(data)
    except Malformed:
        return 2, ""
    out = []
    for after, blocks in shown:
        final = [(slot, block_id) for slot, block_id, votes in blocks if slot // 432000 == epoch and well_formed(now)
                 and well_formed(after) and direct(now, after, slot, block_id, votes, verify)]
        out += final
        if not final:
            break
        epoch, now = epoch + 1, after
    return 0, "".join(f"final {slot} {block_id.hex()}\n" for slot, block_id in out)
