# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# lab.py : makes windows of blocks for the comparison of two engines: accounts, small programs as bytes, transactions, files
import ctypes, hashlib, json, os, random, struct
from pathlib import Path
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

R, seed = random.Random(0), 0
def start(n):
    global seed; seed = n; R.seed(n)
sha = lambda *p: hashlib.sha256(b''.join(p)).digest()
A = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def from58(t):
    n = 0
    for c in t: n = n * 58 + A.index(c)
    return n.to_bytes(32, 'big')
LOADER, SYSTEM = from58('BPFLoaderUpgradeab1e11111111111111111111111'), bytes(32)
RENT, CLOCK, BUDGET = map(from58, ('SysvarRent111111111111111111111111111111111', 'SysvarC1ock11111111111111111111111111111111', 'ComputeBudget111111111111111111111111111111'))
u32, u64 = lambda v: struct.pack('<I', v), lambda v: struct.pack('<Q', v)

def murmur(name):
    d, h = name.encode(), 0
    m = lambda k: ((((k * 0xcc9e2d51) & 0xffffffff) << 15 | ((k * 0xcc9e2d51) & 0xffffffff) >> 17) * 0x1b873593) & 0xffffffff
    whole = len(d) // 4 * 4
    for i in range(0, whole, 4):
        h ^= m(struct.unpack_from('<I', d, i)[0]); h = (h << 13 | h >> 19) & 0xffffffff; h = (h * 5 + 0xe6546b64) & 0xffffffff
    if d[whole:]: h ^= m(int.from_bytes(d[whole:], 'little'))
    h ^= len(d); h ^= h >> 16; h = h * 0x85ebca6b & 0xffffffff; h ^= h >> 13; h = h * 0xc2b2ae35 & 0xffffffff; return h ^ h >> 16
# addresses that only a program can have: not on the curve
P = 2**255 - 19; D = -121665 * pow(121666, P - 2, P) % P
def on_curve(b):
    y = int.from_bytes(b, 'little') & (1 << 255) - 1
    u, v = (y * y - 1) % P, (D * y * y + 1) % P
    x2 = u * pow(v, P - 2, P) % P
    return x2 == 0 or pow(x2, (P - 1) // 2, P) == 1
def derived(program):
    for bump in range(255, -1, -1):
        a = sha(program, bytes([bump]), LOADER, b'ProgramDerivedAddress')
        if not on_curve(a): return a

# --- programs
ins = lambda op, dst=0, src=0, off=0, imm=0: struct.pack('<BBhI', op, dst | src << 4, off, imm & 0xffffffff)
mov = lambda r, v: ins(0xb7, r, imm=v)
call = lambda h: ins(0x85, imm=h)
EXIT = ins(0x95)
OK = mov(0, 0) + EXIT
def elf(text, version=3, entry=0):
    body = struct.pack('<4sBBBBB7sHHIQQQIHHHHHH', b'\x7fELF', 2, 1, 1, 0, 0, bytes(7), 3, 247, 1, (1 << 32) + 8 * entry, 64, 0, version, 64, 56, 1, 0, 0, 0)
    return body + struct.pack('<IIQQQQQQ', 1, 1, 120, 1 << 32, 1 << 32, len(text), len(text), 8) + text
# --- accounts
accounts, keys = {}, {}
rent = lambda n: (n + 128) * 6960
def put(address, owner, data, lamports=None, executable=False): accounts[address] = (owner, lamports or rent(len(data)), executable, data)
count = 0
def fresh(what):
    global count; count += 1
    return sha(b'%s %d %d' % (what.encode(), seed, count))
def wallet():
    s = Ed25519PrivateKey.from_private_bytes(fresh('wallet')); k = s.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
    keys[k] = s; put(k, SYSTEM, b'', 10**11); return k
def empty_program(): k = fresh('program'); put(k, LOADER, bytes(36)); return k
def old_program(file, authority, slot=1):
    k = fresh('program'); d = derived(k); put(k, LOADER, u32(2) + d, executable=True); put(d, LOADER, u32(3) + u64(slot) + b'\1' + authority + file, 10**10); return k

# --- transactions: one signature, and the payer is the authority of everything it touches
short = lambda n: bytes([n]) if n < 128 else bytes([n & 127 | 128, n >> 7])
def transaction(payer, steps, blockhash):
    flags = {payer: 1}
    for prog, metas, _ in steps:
        flags.setdefault(prog, 0)
        for k, w in metas: flags[k] = flags.get(k, 0) | w
    order = [payer] + [k for k in flags if k != payer and flags[k]] + [k for k in flags if k != payer and not flags[k]]
    at = {k: i for i, k in enumerate(order)}
    m = bytes([1, 0, sum(1 for k in order if not flags[k])]) + short(len(order)) + b''.join(order) + blockhash + short(len(steps))
    for prog, metas, data in steps: m += bytes([at[prog]]) + short(len(metas)) + bytes(at[k] for k, _ in metas) + short(len(data)) + data
    return b'\1' + keys[payer].sign(m) + m
limit = lambda n: (BUDGET, [], b'\2' + u32(n))
def version1(payer, steps, blockhash):
    """a transaction of version 1 (SIMD-0385): up to 64 accounts and 4,096 bytes. The limit of units stands in its head, not in an instruction"""
    units = next((struct.unpack_from('<I', d, 1)[0] for p, _, d in steps if p == BUDGET), 1_400_000); steps = [s for s in steps if s[0] != BUDGET]
    order = [payer]; writable = {k for _, m, _ in steps for k, w in m if w}
    for want in (True, False):
        for prog, metas, _ in steps:
            for k in [k for k, _ in metas] + [prog]:
                if k not in order and (k in writable) == want: order.append(k)
    m = bytes([0x81, 1, 0, sum(k not in writable for k in order[1:])]) + u32(0b1100) + blockhash + bytes([len(steps), len(order)]) + b''.join(order) + u32(units) + u32(64 << 20)
    m += b''.join(struct.pack('<BBH', order.index(p), len(a), len(d)) for p, a, d in steps) + b''.join(bytes(order.index(k) for k, _ in a) + d for _, a, d in steps)
    return m + keys[payer].sign(m)
# --- the files of the window
ROW, TICK = 384, 56
z = ctypes.CDLL('libzstd.so.1'); z.ZSTD_decompress.restype = ctypes.c_size_t
def unpack(row, recorded):
    at, length, size = struct.unpack_from('<QQ', row, 24) + struct.unpack_from('<Q', row, 296); data = recorded[at:at + length]
    if not row[16] & 2: return data
    out = ctypes.create_string_buffer(size); assert z.ZSTD_decompress(out, ctypes.c_size_t(size), data, ctypes.c_size_t(length)) == size; return out.raw
def split(b):
    n = struct.unpack_from('<I', b)[0]; at = (4 + 4 * n + 7) // 8 * 8; out = []
    for l in struct.unpack_from('<%dI' % n, b, 4): out.append(b[at:at + l]); at += l
    return out
def tree(leaves):
    row = [sha(b'\0', l) for l in leaves]
    while len(row) > 1: row = [sha(b'\1', row[i], row[min(i + 1, len(row) - 1)]) for i in range(0, len(row), 2)]
    return row[0]
def write(frame, to, blocks):
    """blocks: lists of (what, payer, steps). The frame gives the slots, the headers and the accounts of the chain"""
    index, recorded = (frame / 'slots.idx').read_bytes(), (frame / 'blocks.bin').read_bytes(); total = len(blocks)
    to.mkdir(parents=True, exist_ok=True)
    last = first_hash = index[256:288]; rows = [index[:ROW]]; out = b''; done = 0; names = []; waiting = list(blocks)
    for i in range(1, len(index) // ROW):
        if not waiting: break
        row = bytearray(index[i * ROW:(i + 1) * ROW])
        if row[16] & 1: rows.append(bytes(row)); continue
        block = waiting.pop(0); parts = split(unpack(row, recorded)); header, footer, tick = parts[0], parts[-2], parts[-1]
        txs = [transaction(w, steps, first_hash) for _, w, steps in block]; names += [(b, x[0]) for b, x in zip([total - len(waiting)] * len(block), block)]
        assert all(len(t) <= (4096 if t[0] == 0x81 else 1232) for t in txs) and len(set(txs)) == len(txs)
        entries = []
        for j in range(0, len(txs), 32):
            e = txs[j:j + 32]; last = sha(last, tree([t[-64:] if t[0] == 0x81 else t[1:65] for t in e])); entries.append(u64(1) + last + u64(len(e)) + b''.join(e))
        batches = [u64(len(entries[j:j + 8])) + b''.join(entries[j:j + 8]) for j in range(0, len(entries), 8)]
        last = sha(last); tick = tick[:16] + last + tick[48:]; assert len(tick) == TICK
        parts = [header, *batches, footer, tick]; b = u32(len(parts)) + b''.join(u32(len(p)) for p in parts); b += bytes(-len(b) % 8) + b''.join(parts)
        row[16] &= ~2; row[20:24] = u32(len(parts)); row[24:48] = u64(len(out)) + u64(len(b)) + u64(done); row[48:64] = u32(len(txs)) + u32(len(entries) + 1) + u32(0) + u32(len(txs)); row[64:72] = u64(0)
        row[256:288] = last; row[288:296] = u32(len(header)) + u32(len(footer)); row[296:304] = u64(len(b))
        done += len(txs); out += b + bytes(-len(b) % 8); rows.append(bytes(row))
    (to / 'slots.idx').write_bytes(b''.join(rows)); (to / 'blocks.bin').write_bytes(out); (to / 'receipts.bin').write_bytes(b'')
    old, data = (frame / 'accounts.idx').read_bytes(), (frame / 'accounts.bin').read_bytes(); table = {}
    for i in range(0, len(old), 104):
        r = old[i:i + 104]; at, n = struct.unpack_from('<QI', r, 80); table[r[:32]] = (r, data[at:at + n] if r[93] else b'')
    for k, (owner, lamports, executable, d) in accounts.items():
        assert k not in table; table[k] = (k + owner + u64(lamports) + u64(2**64 - 1) + u64(0) + u32(len(d)) + bytes([executable, 1, 0, 0]) + u64(0), d)
    idx, blob = b'', bytearray()
    for k in sorted(table):
        r, d = table[k]; r = bytearray(r)
        if r[93]: r[80:88] = u64(len(blob)); blob += d + bytes(-len(d) % 8)
        idx += bytes(r)
    (to / 'accounts.idx').write_bytes(idx); (to / 'accounts.bin').write_bytes(blob)
    if not (to / 'parent').exists(): os.symlink((frame / 'parent').resolve(), to / 'parent')
    about = json.loads((frame / 'window.json').read_text()); about['files'] = {}; (to / 'window.json').write_text(json.dumps(about))
    (to / 'names.txt').write_text(''.join('%d %s\n' % n for n in names))
    return done
