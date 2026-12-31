# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# gen.py FRAME TO SEED [MEMO.so] : a window whose blocks deploy, upgrade, extend and call small programs, for the comparison of two engines (SIMD-0706)
# The programs are SBPF v3 files made here. Some call `sol_alloc_free_`, some call system calls that nobody registered, some are wrong in other ways.
import hashlib, json, os, random, struct, sys
from pathlib import Path
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

frame, to, seed = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3])
R = random.Random(seed)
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
ALLOC = murmur('sol_alloc_free_'); assert ALLOC == 0x83F00E8F, hex(ALLOC)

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
alloc = lambda size=8, free=0: mov(1, size) + mov(2, free) + call(ALLOC)
registered = ['sol_log_compute_units_', 'sol_get_stack_height']
off = ['sol_blake3', 'sol_big_mod_exp', 'sol_remaining_compute_units', 'sol_invoke_signed_v2', 'sol_secp256r1_verify', 'sol_get_leaders', 'sol_get_fees_sysvar', 'sol_panic', 'sol_alloc_free', 'entrypoint', '']
listed = ['abort', 'sol_panic_', 'sol_log_', 'sol_sha256', 'sol_sha512', 'sol_get_sysvar', 'sol_memcpy_', 'sol_invoke_signed_c', 'sol_invoke_signed_rust', 'sol_set_return_data', 'sol_keccak256', 'sol_poseidon', 'sol_curve_group_op', 'sol_curve_decompress', 'sol_curve_pairing_map', 'sol_get_epoch_stake', 'sol_try_find_program_address', 'sol_alt_bn128_group_op']
def strange():
    k = R.randrange(4)
    if k == 0: return murmur(R.choice(off))
    if k == 1: return R.getrandbits(32)
    if k == 2: return murmur(R.choice(listed + registered)) ^ 1 << R.randrange(32)
    return ALLOC ^ 1 << R.randrange(32)
wrong = [ins(0x37, 0, imm=0), ins(0xff), ins(0x05, off=9999), ins(0xb7, 12), ins(0x85, 0, 7, imm=ALLOC), ins(0x18, 1), ins(0x67, 1, imm=64), ins(0x85, 0, 1, imm=5000)]
def program():
    """(what it is, file)"""
    k = R.randrange(16)
    skip = lambda t: ins(0x05, off=len(t) // 8) + t + OK          # code that never runs
    if k == 0: return 'clean', elf(OK)
    if k in (1, 2): n = R.choice([1, 1, 2, 3, 6, 10, 40, 300]); return 'alloc', elf(b''.join(alloc(R.choice([0, 1, 8, 100, 32768, 40000, 2**31]), R.choice([0, 0, 0, 1])) for _ in range(n)) + OK)
    if k == 3: return 'alloc never', elf(skip(alloc()))
    if k == 4: return 'strange', elf(call(strange()) + OK)
    if k == 5: return 'strange never', elf(skip(call(strange())))
    if k == 6: return 'known never', elf(skip(call(murmur(R.choice(listed)))))
    if k == 7: return 'known', elf(call(murmur(R.choice(registered))) + OK)
    if k == 8: return 'off', elf(call(murmur(R.choice(off))) + OK)
    if k in (9, 10):                                               # two mistakes: which one is named?
        t = [R.choice(wrong), call(R.choice([ALLOC, strange()]))] + [mov(3, 1)] * R.randrange(3); R.shuffle(t); return 'two mistakes', elf(b''.join(t) + OK)
    if k == 11: return 'alloc in a function', elf(ins(0x85, 0, 1, imm=2) + OK + alloc(R.choice([8, 64])) + EXIT)
    if k == 12: return 'alloc behind the end', elf(OK + alloc())
    if k == 13: return 'other version', elf(R.choice([alloc(), call(strange()), mov(3, 1)]) + OK, version=R.choice([0, 1, 2, 4, 5]))
    if k == 14: return 'cut', elf(alloc() + OK)[:R.randrange(100, 160)]
    t = b''.join(R.choice([mov(R.randrange(10), R.getrandbits(8)), ins(0x07, R.randrange(10), imm=R.getrandbits(16)), alloc(), call(murmur(R.choice(registered + listed))), call(strange()), ins(0x05, off=R.randrange(3)), ins(0x15, R.randrange(10), off=R.randrange(3), imm=R.randrange(3))]) for _ in range(R.randrange(1, 12)))
    return 'random', elf(t + OK + OK)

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
def buffer(file, authority): k = fresh('buffer'); put(k, LOADER, u32(1) + b'\1' + authority + file, 10**9 + rent(len(file))); return k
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
def deploy(payer, prog, buf, size): return (LOADER, [(payer, 1), (derived(prog), 1), (prog, 1), (buf, 1), (RENT, 0), (CLOCK, 0), (SYSTEM, 0), (payer, 1)], u32(2) + u64(size))
def upgrade(payer, prog, buf): return (LOADER, [(derived(prog), 1), (prog, 1), (buf, 1), (payer, 1), (RENT, 0), (CLOCK, 0), (payer, 1)], u32(3))
def extend(payer, prog, more): return (LOADER, [(derived(prog), 1), (prog, 1), (SYSTEM, 0), (payer, 1)], u32(6) + u32(more))
def freeze(payer, prog, other): return (LOADER, [(derived(prog), 1), (payer, 1)] + ([(other, 0)] if other else []), u32(4))   # SetAuthority: nobody, or another key
def close(payer, prog, to): return (LOADER, [(derived(prog), 1), (to, 1), (payer, 1), (prog, 1)], u32(5))
def use(payer, prog, times, accounts_named): return (prog, [(payer, 1)] * accounts_named, bytes([times]))

blocks = [[] for _ in range(6)]          # (what, payer, steps)
def call_it(b, prog, n, edge=None):
    w = wallet()
    # around the exact need: without the feature 3 units a call, with it 100 more
    units = R.choice([None, None, 150 + R.randrange(0, 40), 152 + 3 * n + R.randrange(-3, 4), 152 + 103 * n + R.randrange(-4, 5), 152 + 103 * R.randrange(0, n + 1) + R.randrange(0, 103)])
    blocks[b].append(('call', w, ([limit(max(units, 0))] if units is not None else []) + [use(w, prog, len(blocks[b]) & 255, R.randrange(0, 3))]))
deployed = []
def number(file): return max(1, file.count(call(ALLOC)))
for i in range(420):
    w = wallet(); what, file = program(); prog = empty_program()
    blocks[0].append(('deploy ' + what, w, [limit(1_400_000), deploy(w, prog, buffer(file, w), len(file) + R.choice([0, 0, 100, 5000]))])); deployed.append((w, prog, file))
    w = wallet(); what, file = program(); prog = old_program(elf(OK) if i % 3 else program()[1], w)
    blocks[0].append(('upgrade ' + what, w, [limit(1_400_000), upgrade(w, prog, buffer(file, w))])); deployed.append((w, prog, file))
for i in range(0 if os.environ.get('NO_EXTEND') else 260):   # NO_EXTEND=1: the same tests without ExtendProgram
    w = wallet(); what, file = program(); prog = old_program(file, w)
    blocks[0].append(('extend ' + what, w, [limit(1_400_000), extend(w, prog, R.choice([10240, 10240, 20000, 5]))])); deployed.append((w, prog, file))
for i in range(300):
    w = wallet(); what, file = program(); prog = old_program(file, w)      # was there before: nobody asks whether it may be deployed
    for b in (0, 1, 3): call_it(b, prog, number(file))
for i in range(150 if os.environ.get('FREEZE') else 0):                    # FREEZE=1: a program from before is made final, gets another authority, or is closed
    w = wallet(); what, file = program(); prog = old_program(file, w); k = R.choice([0, 0, 0, 1, 2])
    blocks[0].append((('freeze ', 'new authority ', 'close ')[k] + what, w, [limit(1_400_000), [lambda: freeze(w, prog, None), lambda: freeze(w, prog, wallet()), lambda: close(w, prog, wallet())][k]()])); deployed.append((w, prog, file))
memo = None
if len(sys.argv) > 4:                                                      # a real old program that calls sol_alloc_free_
    memo = Path(sys.argv[4]).read_bytes()
    for i in range(40):
        w = wallet(); prog = old_program(memo, w)
        first = fresh('program'); put(first, from58('BPFLoader1111111111111111111111111111111111'), memo, executable=True)   # as on mainnet
        blocks[0].append(('extend old', w, [limit(1_400_000), extend(w, prog, 10240)])) if i % 2 and not os.environ.get('NO_EXTEND') else blocks[0].append(('upgrade to old', w, [limit(1_400_000), upgrade(w, prog, buffer(memo, w))]))
        for b in (1, 2, 3):
            x = wallet(); n = R.randrange(0, 5)
            blocks[b].append(('call old', x, [limit(R.choice([200_000, 200_000, R.randrange(300, 12000), 150 + R.randrange(2000, 6000)])), (first, [(x, 1)] * n, b'hello %d' % len(blocks[b]))]))
for w, prog, file in deployed:
    for b in (1, 1, 3, 5): call_it(b, prog, number(file))
    if R.random() < .6:
        what, new = program(); blocks[2].append(('upgrade again ' + what, w, [limit(1_400_000), upgrade(w, prog, buffer(new, w))])); call_it(2, prog, 1); call_it(4, prog, number(new))
for b in blocks: R.shuffle(b)

# --- the files of the window
ROW, TICK = 384, 56
index, recorded = (frame / 'slots.idx').read_bytes(), (frame / 'blocks.bin').read_bytes()
import ctypes
z = ctypes.CDLL('libzstd.so.1'); z.ZSTD_decompress.restype = ctypes.c_size_t
def unpack(row):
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
to.mkdir(parents=True, exist_ok=True)
last = first_hash = index[256:288]; rows = [index[:ROW]]; out = b''; done = 0; names = []; waiting = list(blocks)
for i in range(1, len(index) // ROW):
    if not waiting: break
    row = bytearray(index[i * ROW:(i + 1) * ROW])
    if row[16] & 1: rows.append(bytes(row)); continue
    block = waiting.pop(0); parts = split(unpack(row)); header, footer, tick = parts[0], parts[-2], parts[-1]
    txs = [transaction(w, steps, first_hash) for _, w, steps in block]; names += [(b, x[0]) for b, x in zip([6 - len(waiting)] * len(block), block)]
    assert max(map(len, txs)) <= 1232 and len(set(txs)) == len(txs)
    entries = []
    for j in range(0, len(txs), 32):
        e = txs[j:j + 32]; last = sha(last, tree([t[1:65] for t in e])); entries.append(u64(1) + last + u64(len(e)) + b''.join(e))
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
print(done, 'transactions in', 6 - len(waiting), 'blocks,', len(accounts), 'accounts')
