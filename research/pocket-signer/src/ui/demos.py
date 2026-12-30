#!/usr/bin/env python3
"""Demo transactions (MESSAGES, without signatures). All wallets, tokens and tables are made up;
only the well-known programs are real. Writes demos/N.bin and demos.asm."""
import os, struct
from sol import *
H = os.path.dirname(os.path.abspath(__file__))
SYS = bytes(32)
TOKEN = b58dec("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")
ATA = b58dec("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL")
CB = b58dec("ComputeBudget111111111111111111111111111111")
MEMO = b58dec("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr")
ME = TEST_PUB
u32 = lambda n: struct.pack("<I", n)
u64 = lambda n: struct.pack("<Q", n)

def build(version, ixs, lookups=(), config=(), payer=ME):
    """ixs: (program, [(key, signer, writable) or ('T', table, index)], data).
    lookups: (table, [writable indexes], [readonly indexes])."""
    flags = {payer: [True, True]}
    for prog, accs, _ in ixs:
        for a in accs:
            if a[0] == "T": continue
            f = flags.setdefault(a[0], [False, False]); f[0] |= a[1]; f[1] |= a[2]
        flags.setdefault(prog, [False, False])
    rank = lambda k: (not flags[k][0], not flags[k][1])
    keys = [payer] + sorted((k for k in flags if k != payer), key=rank)
    ns = sum(flags[k][0] for k in keys)
    ros = sum(flags[k][0] and not flags[k][1] for k in keys)
    rou = sum(not flags[k][0] and not flags[k][1] for k in keys)
    loaded = [("T", t, i) for t, w, r in lookups for i in w] + [("T", t, i) for t, w, r in lookups for i in r]
    allk = keys + loaded
    idx = lambda a: allk.index(a if a[0] == "T" else a[0])
    bh = made_up("recent blockhash")
    hdr = bytes([ns, ros, rou])
    if version == 1:
        mask = 0; vals = b""
        for bit, v in config: mask |= bit; vals += v
        assert not lookups
        out = b"\x81" + hdr + u32(mask) + bh + bytes([len(ixs), len(keys)]) + b"".join(keys) + vals
        for p, a, d in ixs: out += bytes([keys.index(p), len(a)]) + struct.pack("<H", len(d))
        for p, a, d in ixs: out += bytes(map(idx, a)) + d
        return out
    out = (b"\x80" if version == 0 else b"") + hdr + cu16(len(keys)) + b"".join(keys) + bh + cu16(len(ixs))
    for p, a, d in ixs: out += bytes([keys.index(p)]) + cu16(len(a)) + bytes(map(idx, a)) + cu16(len(d)) + d
    if version == 0:
        out += cu16(len(lookups))
        for t, w, r in lookups: out += t + cu16(len(w)) + bytes(w) + cu16(len(r)) + bytes(r)
    return out

def W(n): return (made_up(n), False, True)
def R(n): return (made_up(n), False, False)
S = (ME, True, True)
def transfer(to, lamports): return (SYS, [S, W(to)], u32(2) + u64(lamports))
def limit(n): return (CB, [], b"\x02" + u32(n))
def price(n): return (CB, [], b"\x03" + u64(n))
def memo(t): return (MEMO, [(ME, True, False)], t.encode())

T1, T2 = made_up("table one"), made_up("table two")
sol = build(None, [limit(450), price(20000), transfer("friend", 1_500_000_000)])
token = build(None, [
    (ATA, [S, W("friend token account"), R("friend"), R("mint"), (SYS, False, False), (TOKEN, False, False)], b"\x01"),
    (TOKEN, [W("my token account"), R("mint"), W("friend token account"), S], b"\x0c" + u64(25_000_000) + b"\x06")])
swap = build(0, [limit(300_000), price(75_000),
    (made_up("swap program"), [S, W("my token account"), W("my other token account"), (TOKEN, False, False),
        ("T", T1, 4), ("T", T1, 9), ("T", T2, 17), ("T", T1, 2), ("T", T2, 3)],
     bytes.fromhex("e517cb977ae3ad2a") + u64(1_000_000_000) + u64(212_440_000) + b"\x32\x00")],
    lookups=[(T1, [4, 9], [2]), (T2, [17], [3])])
v1 = build(1, [transfer("shop", 42_000_000), memo("Order 1207, thank you")],
    config=[(3, u64(5000)), (4, u32(60_000)), (8, u32(65_536)), (16, u32(65_536))])
nasty = build(None, [transfer("friend", 1_000_000), memo("Claim your free airdrop"),
    (TOKEN, [W("my token account"), S], b"\x06\x02\x01" + made_up("thief")),
    (made_up("unknown program"), [S, W("my token account"), W("thief")], bytes.fromhex("deadbeef00ff") + b"\x01" * 6)])
broken = sol + b"\x00"      # one byte stands behind the end

DEMOS = [("SEND 1.5 SOL", sol), ("SEND A TOKEN", token), ("SWAP WITH TABLES", swap),
         ("PAY A SHOP, V1", v1), ("FREE AIRDROP?", nasty), ("BROKEN MESSAGE", broken)]
if __name__ == "__main__":
    os.makedirs(H + "/demos", exist_ok=True)
    a = "; made by demos.py\nDEF DEMO_COUNT EQU %d\nDemoTable:\n" % len(DEMOS)
    for i, (n, m) in enumerate(DEMOS):
        a += "  DW Demo%d, %d, DemoName%d\n" % (i, len(m), i)
    for i, (n, m) in enumerate(DEMOS):
        open(H + "/demos/%d.bin" % (i + 1), "wb").write(m)
        a += 'DemoName%d: DB "%s", 0\n' % (i, n)
        a += "Demo%d:\n" % i
        for j in range(0, len(m), 16): a += "  DB " + ",".join("$%02x" % x for x in m[j:j+16]) + "\n"
        print(i + 1, n, len(m), "bytes")
    open(H + "/demos.asm", "w").write(a)
