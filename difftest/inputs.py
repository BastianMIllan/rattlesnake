#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Inputs for running real programs: Agave's serialized instruction input (ABI v1, aligned), the
memory a program finds at 0x4_0000_0000.

  inputs.py PROGRAM N SEED out.bin [one-region]

writes N cases of `budget: u64, heap: u64, data: u64, count: u64` and that many regions of
`start: u64, writable: u64, len: u64, bytes: [u8; len]`: the address of the instruction's data, and
the input as Agave 4.5.1 splits it with mainnet's features. With `one-region` the input is one
region that may be written, with the same bytes and zeros in the gaps. PROGRAM is one of
memo1, memo3, memo4, ptoken, token2022, config, stake, alt, feature, ata. Most cases are random
instructions on random accounts. For the token programs, about half are well-formed: real token
accounts and mints, with an owner that signs, so that transfers, approvals, burns and the like
run to the end, or fail on one broken rule.
"""
import random
import struct
import sys

ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def b58(s):
    n = 0
    for c in s:
        n = n * 58 + ALPHABET.index(c)
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big") if n else b""
    pad = len(s) - len(s.lstrip("1"))
    out = b"\0" * pad + raw
    assert len(out) == 32, s
    return out


IDS = {
    "memo1": "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo",
    "memo3": "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr",
    "memo4": "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr",
    "ptoken": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
    "token2022": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
    "config": "Config1111111111111111111111111111111111111",
    "stake": "Stake11111111111111111111111111111111111111",
    "alt": "AddressLookupTab1e1111111111111111111111111",
    "feature": "Feature111111111111111111111111111111111111",
    "ata": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
}
SYSTEM = bytes(32)
INPUT = 0x4_0000_0000
ROOM = 10240  # the addresses that Agave leaves free behind an account's data, for its growth


class Account:
    def __init__(self, key, owner, lamports=1_000_000, data=b"", signer=False, writable=True, executable=False):
        self.key, self.owner, self.lamports, self.data = key, owner, lamports, data
        self.signer, self.writable, self.executable = signer, writable, executable


def serialize(accounts, data, program_id):
    """`serialize_parameters_for_abiv1` with mainnet's features: the address of the instruction's
    data, and the regions of the input, each with its start, whether a store may go to it, and its
    bytes. For each account: the place of the same account if it came before, else its flags, key,
    owner, lamports, data and rent epoch. The data is a region of its own. The program may write it
    if the account is writable and the program owns it. In the end: the instruction's data, the
    program's key and the address of each account."""
    regions, start, out = [], INPUT, bytearray(struct.pack("<Q", len(accounts)))
    first, marks = {}, []
    for k, a in enumerate(accounts):
        if id(a) in first:
            marks.append(marks[first[id(a)]])
            out += bytes([first[id(a)]]) + bytes(7)
            continue
        first[id(a)] = k
        marks.append(start + len(out))
        out += bytes([0xFF, a.signer, a.writable, a.executable]) + bytes(4)
        out += a.key + a.owner + struct.pack("<QQ", a.lamports, len(a.data))
        regions.append((start, True, bytes(out)))
        at = start + len(out)
        regions.append((at, a.writable and a.owner == program_id, bytes(a.data)))
        start = at + len(a.data) + ROOM
        out = bytearray((-start) % 8) + struct.pack("<Q", 2**64 - 1)
    out += struct.pack("<Q", len(data))
    data_at = start + len(out)
    out += data + program_id
    out += bytes((-start - len(out)) % 8) + struct.pack(f"<{len(marks)}Q", *marks)
    return data_at, regions + [(start, True, bytes(out))]


def one_region(regions):
    """The same bytes as one region that may be written, with zeros in the gaps."""
    out = bytearray()
    for start, _, data in regions:
        out += bytes(start - INPUT - len(out)) + data
    return [(INPUT, True, bytes(out))]


def case(budget, heap, data_at, regions):
    out = struct.pack("<QQQQ", budget, heap, data_at, len(regions))
    for start, writable, data in regions:
        out += struct.pack("<QQQ", start, writable, len(data)) + data
    return out


def coption_key(rng, key):
    return (struct.pack("<I", 1) + key) if key is not None else bytes(36)


def mint_data(authority, supply, decimals, freeze=None, initialized=True):
    return coption_key(None, authority) + struct.pack("<QBB", supply, decimals, initialized) + coption_key(None, freeze)


def token_data(mint, owner, amount, delegate=None, state=1, native=None, delegated=0, close=None):
    native_part = (struct.pack("<IQ", 1, native) if native is not None else bytes(12))
    return (mint + owner + struct.pack("<Q", amount) + coption_key(None, delegate) + bytes([state])
            + native_part + struct.pack("<Q", delegated) + coption_key(None, close))


def key(rng):
    return bytes(rng.randrange(256) for _ in range(32))


def random_case(rng, program_id):
    n = rng.choice([0, 0, 1, 1, 2, 3, 4, 5])
    accounts = []
    for _ in range(n):
        if accounts and rng.random() < 0.15:
            accounts.append(rng.choice(accounts))
            continue
        size = rng.choice([0, 0, 8, 32, 82, 165, 165, 200, 1024, rng.randrange(300)])
        owner = program_id if rng.random() < 0.6 else rng.choice([SYSTEM, key(rng)])
        accounts.append(Account(key(rng), owner, rng.randrange(1 << 40), bytes(rng.randrange(256) for _ in range(size)),
                                signer=rng.random() < 0.5, writable=rng.random() < 0.8))
    size = rng.choice([0, 1, 1, 2, 4, 8, 9, 10, 17, 33, 64, rng.randrange(200)])
    data = bytes([rng.randrange(40)] if size else []) + bytes(rng.randrange(256) for _ in range(max(0, size - 1)))
    return accounts, data


def memo_case(rng, program_id):
    texts = ["hello", "gm", "Memo (len 5)", "ünïcödé ✓", "", "a" * rng.randrange(600)]
    if rng.random() < 0.7:
        data = rng.choice(texts).encode()
    else:
        data = bytes(rng.randrange(256) for _ in range(rng.randrange(64)))
    accounts = [Account(key(rng), SYSTEM, signer=rng.random() < 0.8) for _ in range(rng.choice([0, 0, 1, 2, 3]))]
    return accounts, data


def token_case(rng, program_id):
    """A token instruction on accounts that mostly make sense: one mint, a few token accounts of
    it, their owners and a delegate, with one rule broken now and then."""
    decimals = rng.choice([0, 2, 6, 9])
    owner_a, owner_b, delegate, authority = key(rng), key(rng), key(rng), key(rng)
    mint_key = key(rng)
    native = rng.random() < 0.1
    supply = rng.randrange(1 << 50)
    mint = Account(mint_key, program_id, 1_461_600, mint_data(authority, supply, decimals, freeze=authority if rng.random() < 0.5 else None))
    amount_a = rng.randrange(1 << 40)
    amount_b = rng.randrange(1 << 40)
    deleg = rng.randrange(amount_a + 1)
    a = Account(key(rng), program_id, 2_039_280 + (amount_a if native else 0),
                token_data(mint_key, owner_a, amount_a, delegate=delegate if rng.random() < 0.3 else None,
                           native=2_039_280 if native else None, delegated=deleg,
                           state=rng.choice([1] * 9 + [2])))
    b = Account(key(rng), program_id, 2_039_280, token_data(mint_key, owner_b, amount_b, native=2_039_280 if native else None))
    sign_a = Account(owner_a, SYSTEM, signer=rng.random() < 0.9, writable=False)
    sign_d = Account(delegate, SYSTEM, signer=True, writable=False)
    sign_m = Account(authority, SYSTEM, signer=rng.random() < 0.9, writable=False)
    amount = rng.choice([0, 1, amount_a, amount_a + 1, rng.randrange(amount_a + 1), deleg])
    op = rng.choice(["transfer", "transfer", "transfer_checked", "approve", "revoke", "mint_to", "burn",
                     "burn_checked", "close", "set_authority", "freeze", "thaw", "sync_native", "mint_to_checked",
                     "approve_checked"])
    if op == "transfer":
        accounts, data = [a, b, rng.choice([sign_a, sign_a, sign_d])], bytes([3]) + struct.pack("<Q", amount)
    elif op == "transfer_checked":
        accounts, data = [a, mint, b, sign_a], bytes([12]) + struct.pack("<QB", amount, rng.choice([decimals, decimals, decimals + 1]))
    elif op == "approve":
        accounts, data = [a, sign_d, sign_a], bytes([4]) + struct.pack("<Q", amount)
    elif op == "approve_checked":
        accounts, data = [a, mint, sign_d, sign_a], bytes([13]) + struct.pack("<QB", amount, decimals)
    elif op == "revoke":
        accounts, data = [a, sign_a], bytes([5])
    elif op == "mint_to":
        accounts, data = [mint, a, sign_m], bytes([7]) + struct.pack("<Q", amount)
    elif op == "mint_to_checked":
        accounts, data = [mint, a, sign_m], bytes([14]) + struct.pack("<QB", amount, decimals)
    elif op == "burn":
        accounts, data = [a, mint, sign_a], bytes([8]) + struct.pack("<Q", amount)
    elif op == "burn_checked":
        accounts, data = [a, mint, sign_a], bytes([15]) + struct.pack("<QB", amount, decimals)
    elif op == "close":
        accounts, data = [a, b, sign_a], bytes([9])
    elif op == "set_authority":
        accounts, data = [a, sign_a], bytes([6, rng.choice([2, 3])]) + bytes([1]) + key(rng)
    elif op == "freeze":
        accounts, data = [a, mint, sign_m], bytes([10])
    elif op == "thaw":
        accounts, data = [a, mint, sign_m], bytes([11])
    else:
        accounts, data = [a], bytes([17])
    if rng.random() < 0.15:
        # One broken rule: a wrong owner, a short account, a missing account or a stray byte.
        what = rng.randrange(4)
        if what == 0:
            rng.choice(accounts).owner = key(rng)
        elif what == 1:
            t = rng.choice(accounts)
            t.data = t.data[:rng.randrange(len(t.data) + 1)]
        elif what == 2 and accounts:
            accounts.pop(rng.randrange(len(accounts)))
        else:
            data = data + bytes([rng.randrange(256)])
    return accounts, data


def main():
    if len(sys.argv) not in (5, 6) or sys.argv[5:] not in ([], ["one-region"]):
        raise SystemExit(__doc__)
    program, n, seed, path = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    rng = random.Random(seed)
    program_id = b58(IDS[program])
    out = bytearray()
    for _ in range(n):
        if program in ("ptoken", "token2022") and rng.random() < 0.6:
            accounts, data = token_case(rng, program_id)
        elif program.startswith("memo") and rng.random() < 0.7:
            accounts, data = memo_case(rng, program_id)
        else:
            accounts, data = random_case(rng, program_id)
        budget = rng.choice([200_000] * 6 + [1_400_000, rng.randrange(1, 3000), rng.randrange(1, 300)])
        heap = 32 * 1024
        data_at, regions = serialize(accounts, data, program_id)
        out += case(budget, heap, data_at, one_region(regions) if sys.argv[5:] else regions)
    open(path, "wb").write(out)


if __name__ == "__main__":
    main()
