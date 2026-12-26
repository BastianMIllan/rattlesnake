#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""The same bytes a second way:  again.py WINDOW RESULTS_DIR [PROCESSES]

Writes every legacy and v0 transaction of a window (../one-hour/data/FORMAT.md) again as v1, in the ways of the replay (keep, drop, renumber, both, blank, bare),
with a reader, a writer and a calculation of the settings of its own. Then it compares the number of these transactions and the sum of their hashes,
block by block, with RESULTS_DIR/bytes.csv, which the replay wrote about what it ran.

The addresses out of lookup tables come from the tables in the window and from what was added to them since. The digest in the receipt of the
transaction says whether they are right. For tables that another program has filled, `ask.py RESULTS_DIR` asks a public server; run this once more then."""
import ctypes, hashlib, mmap, os, struct, sys
from collections import Counter
from multiprocessing import Pool

Z = ctypes.CDLL("libzstd.so.1")
Z.ZSTD_decompress.restype = ctypes.c_size_t
Z.ZSTD_decompress.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t]
at, sha = struct.unpack_from, hashlib.sha256


def key(text):
    n = 0
    for c in text:
        n = n * 58 + "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".index(c)
    return n.to_bytes(32, "big")


BUDGET, TABLES = key("ComputeBudget111111111111111111111111111111"), key("AddressLookupTab1e1111111111111111111111111")
NAMES, LIST = ("keep", "drop", "renumber", "blank", "both", "bare"), key("Sysvar1nstructions1111111111111111111111111")
ED25519, K1, R1 = key("Ed25519SigVerify111111111111111111111111111"), key("KeccakSecp256k11111111111111111111111111111"), key("Secp256r1SigVerify1111111111111111111111111")
VOTE, VOTE_FEATURE = key("Vote111111111111111111111111111111111111111"), key("AnAP9zPV4KL7czAPQbFhpDKV2tx7g4UGNbK9wvXwjaRo")
# an instruction for one of these programs counts 3,000 units where nobody set a limit, any other one 200,000 (solana-builtins-default-costs)
CHEAP = {BUDGET, ED25519, K1, bytes(32), *map(key, ("BPFLoaderUpgradeab1e11111111111111111111111", "BPFLoader1111111111111111111111111111111111", "BPFLoader2111111111111111111111111111111111", "LoaderV411111111111111111111111111111111111"))}


def short(b, p):
    n = shift = 0
    while True:
        n |= (b[p] & 127) << shift
        p, shift = p + 1, shift + 7
        if b[p - 1] < 128:
            return n, p


def read(b, p):
    "a transaction without version or of version 0"
    signers, q = short(b, p)
    signatures, q = b[q : q + 64 * signers], q + 64 * signers
    v0 = b[q] == 128
    q += v0
    assert b[q] == signers
    ro_signers, ro_others = b[q + 1], b[q + 2]
    n, q = short(b, q + 3)
    keys, q = [b[q + 32 * i : q + 32 * i + 32] for i in range(n)], q + 32 * n
    blockhash = b[q : q + 32]
    many, q = short(b, q + 32)
    calls, lookups = [], []
    for _ in range(many):
        program = b[q]
        a, q = short(b, q + 1)
        accounts, q = b[q : q + a], q + a
        d, q = short(b, q)
        calls.append((program, accounts, b[q : q + d]))
        q += d
    if v0:
        tables, q = short(b, q)
        for _ in range(tables):
            table, (w, q) = b[q : q + 32], short(b, q + 32)
            writable, (r, q) = b[q : q + w], short(b, q + w)
            lookups.append((table, writable, b[q : q + r]))
            q += r
    return q, signers, ro_signers, ro_others, keys, blockhash, calls, lookups, signatures


def settings(keys, calls):
    "priority fee in lamports, units, bytes of loaded accounts, heap, as the runtime takes them from the instructions of an old transaction"
    asked = {}
    for program, _, data in calls:
        if keys[program] == BUDGET:
            kind = data[0]
            assert kind in (1, 2, 3, 4) and kind not in asked
            asked[kind] = at("<Q" if kind == 3 else "<I", data, 1)[0]
    units = asked.get(2)
    if units is None:
        units = sum(3_000 if keys[p] in CHEAP or keys[p] == VOTE and not vote_feature else 200_000 for p, _, _ in calls)
    units = min(units, 1_400_000)
    return struct.pack("<QIII", (asked.get(3, 0) * units + 999_999) // 1_000_000, units, min(asked.get(4, 1 << 26), 1 << 26), asked.get(1, 32 << 10))


def bare(asked, values):
    "of the settings only what the sender had set: which ones, and their values"
    parts = [(bits, values[a:b]) for kind, bits, a, b in ((3, 3, 0, 8), (2, 4, 8, 12), (4, 8, 12, 16), (1, 16, 16, 20)) if kind in asked]
    return sum(bits for bits, _ in parts), b"".join(v for _, v in parts)


def write(way, tx, writable, readonly, mask, values):
    "way 0: all instructions stay. 1: those for the compute budget go. 2: and signature checks name the other instructions by their new numbers. 3: they stay with zeros for values. 4: as 2, and the number of the check behind a signed message is the new one. 5: as 0; only the settings are fewer"
    _, signers, ro_signers, ro_others, keys, blockhash, calls, _, signatures = tx
    n, w, r = len(keys), len(writable), len(readonly)
    both = keys + writable + readonly
    can_write = [*range(n - ro_others), *range(n, n + w)]
    cannot = [*range(n - ro_others, n), *range(n + w, n + w + r)]
    left = [i for i, c in enumerate(calls) if way in (0, 3, 5) or keys[c[0]] != BUDGET]
    if len(left) < len(calls):
        used = {x for i in left for x in calls[i][1]}
        gone = {i for i in range(n) if keys[i] == BUDGET} - used
        can_write, cannot = [i for i in can_write if i not in gone], [i for i in cannot if i not in gone]
    places = can_write + cannot
    new, number = {old: i for i, old in enumerate(places)}, {old: i for i, old in enumerate(left)}
    heads, bodies, behind = [], [], {}
    for i, (program, _, data) in enumerate(calls):
        if way == 4 and keys[program] == ED25519 and data:
            for j in range(min(data[0], (len(data) - 2) // 14)):
                offset, size, message = at("<HHH", data, 10 + 14 * j)
                if message < len(calls) and calls[message][2][offset + size : offset + size + 2] == struct.pack("<H", i):
                    behind[message, offset + size] = number[i]
    for i in left:
        program, accounts, data = calls[i]
        name = keys[program]
        if way in (2, 4) and data and name in (ED25519, K1, R1):
            data = bytearray(data)
            for j in range(data[0]):
                for field in ((3, 6, 11) if name == K1 else (4, 8, 14)):
                    p = field + j * (11 if name == K1 else 14)
                    if name == K1 and p < len(data) and data[p] < len(calls):
                        data[p] = number[data[p]]
                    elif name != K1 and p + 1 < len(data) and at("<H", data, p)[0] < len(calls):
                        struct.pack_into("<H", data, p, number[at("<H", data, p)[0]])
        for (_, place), new_number in ((k, v) for k, v in behind.items() if k[0] == i):
            data = data[:place] + bytes([new_number]) + data[place + 1 :]
        if way == 3 and name == BUDGET:
            data = data[:1] + bytes(len(data) - 1)
        heads.append(struct.pack("<BBH", new[program], len(accounts), len(data)))
        bodies.append(bytes(new[a] for a in accounts) + data)
    out = struct.pack("<BBBBI", 0x81, signers, ro_signers, len(cannot), mask) + blockhash + bytes((len(left), len(places)))
    return b"".join([out, *(both[i] for i in places), values, *heads, *bodies, signatures])


def view(name):
    with open(name, "rb") as f:
        return mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)


def start(folder):
    global rows, blocks, receipts, tables, vote_feature
    index, blocks, receipts = view(folder + "/slots.idx"), view(folder + "/blocks.bin"), view(folder + "/receipts.bin")
    rows = [index[i : i + 384] for i in range(0, len(index), 384)]
    tables = vote_feature = None


def transactions(r):
    "of one block: number, bytes, place"
    components, begin, packed, count, size = at("<I", r, 20)[0], *at("<QQ", r, 24), at("<I", r, 48)[0], at("<Q", r, 296)[0]
    out = ctypes.create_string_buffer(size)
    assert Z.ZSTD_decompress(out, size, blocks[begin : begin + packed], packed) == size
    b, n, p = out.raw, 0, (4 + 4 * components + 7) & ~7
    for length in at(f"<{components}I", b, 4):
        end, batch, q = p + length, at("<Q", b, p)[0], p + 8
        for _ in range(batch):
            many, q = at("<Q", b, q + 40)[0], q + 48
            for _ in range(many):
                if b[q] == 0x81:
                    k, a = b[q + 40], b[q + 41]
                    h = q + 42 + 32 * a + 4 * bin(at("<I", b, q + 4)[0]).count("1")
                    stop = h + 4 * k + sum(b[h + 4 * i + 1] + at("<H", b, h + 4 * i + 2)[0] for i in range(k)) + 64 * b[q + 1]
                    yield n, b, q, None
                else:
                    tx = read(b, q)
                    stop = tx[0]
                    yield n, b, q, tx
                n, q = n + 1, stop
        p = end
    assert n == count


def longer(numbers):
    "the addresses that were added to lookup tables, in order"
    out = []
    for i in numbers:
        r = rows[i]
        if at("<I", r, 16)[0] & 1:
            continue
        first = at("<Q", r, 40)[0]
        for n, b, q, tx in transactions(r):
            if tx is None:
                k, a = b[q + 40], b[q + 41]
                keys = [b[q + 42 + 32 * j : q + 74 + 32 * j] for j in range(a)]
                if TABLES not in keys:
                    continue
                h = q + 42 + 32 * a + 4 * bin(at("<I", b, q + 4)[0]).count("1")
                d, calls = h + 4 * k, []
                for j in range(k):
                    p, c, l = at("<BBH", b, h + 4 * j)
                    calls.append((p, b[d : d + c], b[d + c : d + c + l]))
                    d += c + l
            else:
                keys, calls = tx[4], tx[6]
                if TABLES not in keys:
                    continue
            if receipts[72 * (first + n)] == 0:
                for p, accounts, data in calls:
                    if p < len(keys) and keys[p] == TABLES and data[:4] == b"\2\0\0\0" and accounts[0] < len(keys):
                        m = at("<Q", data, 4)[0]
                        out.append((i, n, keys[accounts[0]], data[12 : 12 + 32 * m]))
    return out


def digest(writable, readonly):
    return sha(struct.pack("<I", len(writable)) + b"".join(writable) + struct.pack("<I", len(readonly)) + b"".join(readonly)).digest()[:8]


def part(numbers):
    lines, seen, why, lost, largest = [], Counter(), Counter(), set(), 0
    for r in (rows[i] for i in numbers):
        if at("<I", r, 16)[0] & 1:
            continue
        slot, first, total, sums = at("<Q", r)[0], at("<Q", r, 40)[0], 0, 0
        for n, _, begin, tx in transactions(r):
            if tx is None:
                seen["v1"] += 1
                continue
            keys, calls = tx[4], tx[6]
            writable, readonly = [], []
            for table, w, ro in tx[7]:
                have = tables.get(table, b"")
                writable += [have[32 * i : 32 * i + 32] for i in w]
                readonly += [have[32 * i : 32 * i + 32] for i in ro]
            if tx[7]:
                right = receipts[72 * (first + n) + 64 : 72 * (first + n) + 72]
                if digest(writable, readonly) != right:
                    seen["addresses not found"] += 1
                    lost.update(t[0] for t in tx[7])
                    continue
            values = settings(keys, calls)
            programs = {keys[c[0]] for c in calls}
            last = None
            ways = [0, 1] if BUDGET in programs else [0]
            ways += [2, 4] * bool(BUDGET in programs and programs & {ED25519, K1, R1}) + [3] * bool(BUDGET in programs and LIST in keys + writable + readonly)
            asked = {c[2][0] for c in calls if keys[c[0]] == BUDGET}
            ways += [5] * (not asked >= {2, 4})
            for way in ways:
                try:
                    text = write(way, tx, writable, readonly, *(bare(asked, values) if way == 5 else (31, values)))
                    if len(text) > 4096:
                        raise ValueError("larger than 4,096 bytes")
                except (ValueError, KeyError, struct.error) as e:
                    why[type(e).__name__ + " " + str(e), way] += 1
                    continue
                if way in (2, 4) and text == last:
                    continue
                last = text
                total += 1
                sums += int.from_bytes(sha(struct.pack("<IB", n, way) + text).digest()[:16], "big")
                seen[NAMES[way]] += 1
                largest = max(largest, len(text))
                if way < 2:
                    seen["bytes as they were, " + NAMES[way]] += tx[0] - begin
                    seen["bytes now, " + NAMES[way]] += len(text)
                    seen["over 1,232 bytes, " + NAMES[way]] += len(text) > 1232
            seen["old"] += 1
        if total:
            lines.append((slot, total, sums % 2**128))
    return lines, seen, why, lost, largest


def state(folder):
    "the lookup tables at the beginning of a window, and whether the vote program costs 200,000 units"
    index, data = view(folder + "/accounts.idx"), view(folder + "/accounts.bin")
    tables, feature = {}, False
    for p in range(0, len(index), 104):
        if index[p + 93]:
            if index[p + 32 : p + 64] == TABLES:
                begin, length = at("<Q", index, p + 80)[0], at("<I", index, p + 88)[0]
                tables[index[p : p + 32]] = data[begin + 56 : begin + length]
            elif index[p : p + 32] == VOTE_FEATURE:
                feature = data[at("<Q", index, p + 80)[0]] == 1
    return tables, feature


def ready(folder, all_tables, feature):
    global tables, vote_feature
    start(folder)
    tables, vote_feature = all_tables, feature


if __name__ == "__main__":
    window, results, processes = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else os.cpu_count()
    theirs = {int(s): (int(n), x) for s, n, x in (l.split(",") for l in open(results + "/bytes.csv").read().split())}
    limit = os.path.getsize(window + "/slots.idx") // 384
    with open(window + "/slots.idx", "rb") as f:
        slots = [at("<Q", f.read(384))[0] for _ in range(limit)]
    limit = 1 + max(i for i, s in enumerate(slots) if s in theirs)
    chunks = [range(i, min(i + 32, limit)) for i in range(1, limit, 32)]
    tables, feature = state(window)
    before = len(tables)
    with Pool(processes, start, (window,)) as pool:
        added = sorted(x for l in pool.imap_unordered(longer, chunks) for x in l)
    for _, _, table, addresses in added:
        tables[table] = tables.get(table, b"") + addresses
    # what a public server says about the others (ask.py). A table only grows, so what it has today begins with what it had then
    if os.path.exists(results + "/tables.tsv"):
        for table, content in (map(bytes.fromhex, l.split()) for l in open(results + "/tables.tsv")):
            if len(content) >= len(tables.get(table, b"")):
                tables[table] = content
    lines, seen, why, lost, largest = [], Counter(), Counter(), set(), 0
    with Pool(processes, ready, (window, tables, feature)) as pool:
        for l, s, w, m, g in pool.imap_unordered(part, chunks):
            lines, seen, why, lost, largest = lines + l, seen + s, why + w, lost | m, max(largest, g)
    with open(results + "/missing.txt", "w") as f:
        f.writelines(t.hex() + "\n" for t in sorted(lost))
    mine = {s: (n, f"{x:032x}") for s, n, x in lines}
    different = [s for s in mine.keys() | theirs.keys() if mine.get(s) != theirs.get(s)]
    print(f"{before:,} lookup tables at the beginning, {len(added):,} additions to them")
    print("transactions:", ", ".join(f"{k} {n:,}" for k, n in sorted(seen.items())), f"| largest now {largest:,} bytes | not written: {dict(why)}")
    print(f"{sum(n for n, _ in mine.values()):,} written here, {sum(n for n, _ in theirs.values()):,} by the replay; {len(theirs):,} blocks, {len(different):,} different", *sorted(different)[:5])
    if lost:
        print(f"{len(lost)} tables are not in the window as they were needed. ask.py gets them; run this again then")
    sys.exit(bool(different))
