#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""The full receipt of one transaction, read again from the public block archive. For finding out what a difference is.

  receipt.py SLOT INDEX          everything that the archive holds for this transaction, and its record in receipts.bin
  receipt.py SLOT                one line for every transaction of the block
  receipt.py --check SLOT ...    compares the whole block (bytes, row, every record) with the files of the window

  --dir=DIR   the window                          --json   print the receipt as json only
  --offline   never open a connection: only blocks that were read before (../work/slices)

This program shares no code with hourtool. The archive is read by carlib.py, which checks every object against its content id."""
import base64, hashlib, http.client, json, os, struct, sys, time

from common import HERE, places
import carlib
from carlib import b58
from collect import error

HOST = "files.old-faithful.net"
LIMIT = 10_000
opt = {a.split("=")[0]: a.split("=", 1)[-1] for a in sys.argv[1:] if a.startswith("--")}
arg = [int(a) for a in sys.argv[1:] if not a.startswith("--")]
DIR = opt.get("--dir") or sys.exit(__doc__)
if os.path.exists(DIR + "/SEALED") and "--check" not in opt:
    sys.exit("this window is closed, see its file SEALED")


def slice_of(slot):
    """The bytes of one block in the archive."""
    P = struct.unpack("<Q", open(DIR + "/slots.idx", "rb").read(8))[0]
    keep = HERE + "/../work/slices/%d.car" % slot
    if os.path.exists(keep):
        return open(keep, "rb").read()
    if "--offline" in opt:
        sys.exit("slot %d was not read before; run this once without --offline" % slot)
    f = HERE + "/../work/slot-ranges-%d.raw" % P
    at, n = struct.unpack_from("<QI", open(f, "rb").read(), 12 * (slot - (P - 300))) if os.path.exists(f) else places(slot, 1)[0]
    if n == 0:
        sys.exit("slot %d was skipped" % slot)
    e = slot // 432000
    for attempt in range(5):
        try:
            c = http.client.HTTPSConnection(HOST, timeout=60)
            c.request("GET", "/%d/epoch-%d.car" % (e, e), headers={"User-Agent": "range-reader/1", "Range": "bytes=%d-%d" % (at, at + n - 1)})
            r = c.getresponse()
            b = r.read()
            if r.status != 206 or len(b) != n:
                raise OSError("HTTP %d, %d of %d bytes" % (r.status, len(b), n))
            break
        except (OSError, http.client.HTTPException) as x:
            if attempt == 4:
                sys.exit("archive: %s" % x)
            time.sleep(3 * (attempt + 1))
    os.makedirs(HERE + "/../work/slices", exist_ok=True)
    open(keep + ".part", "wb").write(b)
    os.replace(keep + ".part", keep)
    return b


class Block:
    """One block of the archive with raw transactions and raw receipts in the order of the ledger."""

    def __init__(self, slot):
        self.slot = slot
        raw = slice_of(slot)
        i, obj, blk = 0, {}, None
        while i < len(raw):
            n, j = carlib.varint(raw, i)
            o = raw[j : j + n]
            if len(o) != n or o[:4] != b"\x01\x71\x12\x20" or hashlib.sha256(o[36:]).digest() != o[4:36]:
                raise ValueError("content id at byte %d" % i)
            v, e = carlib.cbor(o, 36)
            if e != n:
                raise ValueError("bytes behind an object")
            obj[bytes(o[:36])] = v
            if v[0] == 2:
                blk = v
            i = j + n
        find = lambda c: obj[bytes(c[1:]) if len(c) == 37 and c[0] == 0 else bytes(c)]
        if blk[1] != slot:
            raise ValueError("another slot")
        self.parent, self.time, self.height, (self.header, self.footer), self.id = blk[4]
        self.ends = blk[2]
        self.entries, self.wire, self.meta = [], [], []
        for c in blk[3]:
            e = find(c)
            rows = [find(t) for t in e[3]]
            for t in rows:
                if t[3] != slot or t[4] != len(self.wire):
                    raise ValueError("order of the transactions")
                self.wire.append(carlib.frame(t[1]))
                self.meta.append(carlib.unzstd(carlib.frame(t[2])))
            self.entries.append((e[1], e[2], len(rows)))

    def parts(self):
        """The components of the block as FORMAT.md describes them."""
        out, at, open_n, body = [bytes(8) + self.header], 0, 0, b""
        for i, (hashes, tip, n) in enumerate(self.entries):
            body += struct.pack("<Q", hashes) + tip + struct.pack("<Q", n) + b"".join(self.wire[at : at + n])
            at += n
            open_n += 1
            last = i + 1 == len(self.entries)
            if self.ends[i][1] >= 0 or last:
                if last:
                    out.append(bytes(8) + self.footer)
                out.append(struct.pack("<Q", open_n) + body)
                open_n, body = 0, b""
        return out


def raw_receipt(meta):
    """Field number to list of values, exactly as stored."""
    m = {}
    for f, w, v in carlib.pb(meta):
        m.setdefault(f, []).append((w, v))
    return m


def record(meta):
    """The 72 bytes of receipts.bin, made from FORMAT.md."""
    m = raw_receipt(meta)
    one = lambda f, d=0: m[f][0][1] if f in m else d
    err = next((bytes(x) for a, _, x in carlib.pb(one(1)) if a == 1), b"") if 1 in m else b""
    post = sum((carlib.nums(w, v) for w, v in m.get(4, [])), [])
    u32 = lambda n: struct.pack("<I", n)
    d8 = lambda b: hashlib.sha256(b).digest()[:8]
    log, size, said = b"", 0, False
    for _, l in m.get(6, []):
        if size + len(l) >= LIMIT:
            if not said:
                log += u32(13) + b"Log truncated"
                said = True
        else:
            size += len(l)
            log += u32(len(l)) + l
    inner = b""
    for _, v in m.get(5, []):
        index, rows = 0, []
        for f, _, x in carlib.pb(v):
            if f == 1:
                index = x
            else:
                q = {a: y for a, _, y in carlib.pb(x)}
                rows.append(u32(q.get(1, 0)) + u32(len(q.get(2, b""))) + q.get(2, b"") + u32(len(q.get(3, b""))) + q.get(3, b"") + u32(q.get(4, 0)))
        inner += u32(index) + u32(len(rows)) + b"".join(rows)
    ret = b"\0"
    if 14 in m:
        q = {a: x for a, _, x in carlib.pb(one(14))}
        ret = b"\1" + q[1] + u32(len(q.get(2, b""))) + q.get(2, b"")
    w, r = [v for _, v in m.get(12, [])], [v for _, v in m.get(13, [])]
    flags = (1 if said else 0) | (2 if one(11) else 0) | (4 if one(10) else 0)
    return (
        bytes([len(err)]) + err.ljust(15, b"\0") + struct.pack("<QQII", one(2), post[0], one(16), flags)
        + d8(log) + d8(inner) + d8(ret) + d8(u32(len(w)) + b"".join(w) + u32(len(r)) + b"".join(r))
    )


def keys_of(wire):
    """version, signatures, static addresses, [(program index, accounts, data)], lookups [(table, writable, readonly)]"""
    b, i = wire, 0

    def short():
        nonlocal i
        v, i = carlib.varint(b, i)
        return v

    def take(n):
        nonlocal i
        i += n
        return b[i - n : i]

    if b[0] == 0x81:
        i = 1
        head, mask = take(3), struct.unpack("<I", take(4))[0]
        take(32)
        ni, na = take(2)
        keys = [take(32) for _ in range(na)]
        take((8 if mask & 3 == 3 else 0) + 4 * bin(mask >> 2 & 7).count("1"))
        rows = [struct.unpack("<BBH", take(4)) for _ in range(ni)]
        ix = [(p, take(a), take(d)) for p, a, d in rows]
        return "1", [take(64) for _ in range(head[0])], keys, ix, []
    sigs = [take(64) for _ in range(short())]
    v = "legacy"
    if b[i] & 0x80:
        v = str(take(1)[0] & 127)
    take(3)
    keys = [take(32) for _ in range(short())]
    take(32)
    ix = []
    for _ in range(short()):
        p = take(1)[0]
        a = take(short())
        ix.append((p, a, take(short())))
    look = []
    if v == "0":
        for _ in range(short()):
            t = take(32)
            w = take(short())
            look.append((t, w, take(short())))
    return v, sigs, keys, ix, look


def show(record72):
    n = record72[0]
    fee, payer, units, flags = struct.unpack("<QQII", record72[16:40])
    return dict(error=error(record72[1 : 1 + n])[0] if n else None, fee=fee, payer_after=payer, units=units, flags=flags,
                logs=record72[40:48].hex(), inner=record72[48:56].hex(), returned=record72[56:64].hex(), loaded=record72[64:72].hex())


def full(block, i):
    m = raw_receipt(block.meta[i])
    one = lambda f, d=None: m[f][0][1] if f in m else d
    v, sigs, keys, ix, look = keys_of(block.wire[i])
    writable, readonly = [b58(x) for _, x in m.get(12, [])], [b58(x) for _, x in m.get(13, [])]
    names = [b58(k) for k in keys] + writable + readonly
    call = lambda p, a, d: dict(program=names[p] if p < len(names) else p, accounts=[names[x] if x < len(names) else x for x in a], data=bytes(d).hex())
    inner = []
    for _, x in m.get(5, []):
        index, rows = 0, []
        for f, _, y in carlib.pb(x):
            if f == 1:
                index = y
            else:
                q = {a: z for a, _, z in carlib.pb(y)}
                rows.append(dict(call(q.get(1, 0), q.get(2, b""), q.get(3, b"")), height=q.get(4, 0)))
        inner.append(dict(index=index, instructions=rows))
    e = next((bytes(x) for a, _, x in carlib.pb(one(1)) if a == 1), b"") if 1 in m else None
    r = {a: x for a, _, x in carlib.pb(one(14))} if 14 in m else None
    lam = lambda f: sum((carlib.nums(w, x) for w, x in m.get(f, [])), [])
    pre, post = lam(3), lam(4)
    return dict(
        slot=block.slot, index=i, signature=b58(sigs[0]), version=v, wire=base64.b64encode(block.wire[i]).decode(),
        error=error(e)[0] if e else None, fee=one(2, 0), units=one(16),
        balances=[dict(address=a, before=x, after=y) for a, x, y in zip(names, pre, post)],
        instructions=[call(*x) for x in ix], lookups=[dict(table=b58(t), writable=list(w), readonly=list(o)) for t, w, o in look],
        inner=inner, no_inner_recorded=bool(one(10, 0)), log=[l.decode("utf-8", "replace") for _, l in m.get(6, [])], no_log_recorded=bool(one(11, 0)),
        returned=r and dict(program=b58(r[1]), data=bytes(r.get(2, b"")).hex()),
    )


def rows_of(slot):
    """Row of the slot, unpacked block and records in the files of the window."""
    with open(DIR + "/slots.idx", "rb") as f:
        P = struct.unpack("<Q", f.read(8))[0]
        f.seek(384 * (slot - P))
        row = f.read(384)
    at, n, first, count = struct.unpack_from("<QQQI", row, 24)
    with open(DIR + "/blocks.bin", "rb") as f:
        f.seek(at)
        packed = f.read(n)
    with open(DIR + "/receipts.bin", "rb") as f:
        f.seek(72 * first)
        rec = f.read(72 * count)
    return row, carlib.unzstd(packed), rec


def check(slot):
    """Everything about one block, made again from the archive, against the files. Returns what differs."""
    b, bad = Block(slot), []
    row, body, rec = rows_of(slot)
    mine = b"".join(record(m) for m in b.meta)
    for i in range(max(len(mine), len(rec)) // 72):
        if mine[72 * i : 72 * i + 72] != rec[72 * i : 72 * i + 72]:
            bad.append("receipt %d: archive %s file %s" % (i, show(mine[72 * i : 72 * i + 72]), show(rec[72 * i : 72 * i + 72])))
    parts = b.parts()
    head = struct.pack("<I%dI" % len(parts), len(parts), *map(len, parts))
    if head.ljust((len(head) + 7) & ~7, b"\0") + b"".join(parts) != body:
        bad.append("bytes of the block")
    q = struct.unpack_from("<QQIIQQQIIIIQQq", row, 0)
    failed = sum(1 for i in range(0, len(mine), 72) if mine[i])
    units = sum(struct.unpack_from("<I", mine, i + 32)[0] for i in range(0, len(mine), 72))
    sigs = sum(len(keys_of(w)[1]) for w in b.wire)
    want = (slot, b.parent, 2, len(parts), q[4], q[5], q[6], len(b.wire), len(b.entries), failed, sigs, units, b.height, b.time)
    if q != want:
        bad.append("row: archive %s file %s" % (want, q))
    if row[160:192] != b.id or row[192:224] != b.header[-32:] or row[256:288] != b.entries[-1][1] or row[224:256] != b.footer[7 - 1 : 7 - 1 + 32]:
        bad.append("hashes in the row")
    if struct.unpack_from("<IIQ", row, 288) != (len(b.header), len(b.footer), len(body)) or any(row[304:]):
        bad.append("lengths in the row")
    return bad, len(b.wire)


if __name__ == "__main__":
    if not arg:
        sys.exit(__doc__)
    if "--check" in opt:
        total = wrong = 0
        for s in arg:
            bad, n = check(s)
            total += n
            wrong += bool(bad)
            print(s, "transactions", n, "equal" if not bad else "DIFFERENT")
            for x in bad[:5]:
                print("   ", x)
        print("blocks", len(arg), "transactions", total, "blocks that differ", wrong)
        sys.exit(1 if wrong else 0)
    block = Block(arg[0])
    if len(arg) == 1:
        for i, m in enumerate(block.meta):
            r = show(record(m))
            v, sigs, keys, ix, _ = keys_of(block.wire[i])
            print(i, b58(sigs[0]), "version", v, "units", r["units"], "fee", r["fee"], "error", r["error"])
        sys.exit()
    x = full(block, arg[1])
    if "--json" in opt:
        print(json.dumps(x))
        sys.exit()
    print(json.dumps(x, indent=1))
    have = rows_of(arg[0])[2][72 * arg[1] : 72 * arg[1] + 72]
    print("record in the window ", show(have))
    print("record of the archive", show(record(block.meta[arg[1]])), "EQUAL" if have == record(block.meta[arg[1]]) else "DIFFERENT")
