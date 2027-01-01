# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# gen670.py FRAME TO SEED : a window whose blocks call `sol_invoke_signed_v2` (SIMD-0670) in good and in bad ways, for the comparison of two engines
# One program does everything: it copies a list of orders to its heap, writes into its accounts, calls other programs, writes again, and gives back a piece of its memory.
import sys
from pathlib import Path
import lab
from lab import *

old_kind = lab.transaction
def transaction(payer, steps, blockhash):
    """the old kind if everything fits, otherwise version 1"""
    if len({payer, *(x for p, m, _ in steps for x in [p] + [y for y, _ in m])}) <= 35:
        t = old_kind(payer, steps, blockhash)
        if len(t) <= 1232: return t
    return version1(payer, steps, blockhash)
lab.transaction = transaction
frame, to = Path(sys.argv[1]), Path(sys.argv[2]); start(int(sys.argv[3])); NEW = not os.environ.get('OLD_CALL')
HEAP, INPUT, STACK, SPARE = 3 << 32, 4 << 32, 2 << 32, 10240
DEPRECATED, LOADER2 = from58('BPFLoader1111111111111111111111111111111111'), from58('BPFLoader2111111111111111111111111111111111')
COMPUTE, STAKE, VOTE, ED = from58('ComputeBudget111111111111111111111111111111'), from58('Stake11111111111111111111111111111111111111'), from58('Vote111111111111111111111111111111111111111'), from58('Ed25519SigVerify111111111111111111111111111')

# --- the program
load, store = lambda d, s, off=0: ins(0x79, d, s, off), lambda d, off, s: ins(0x7b, d, s, off)
copy, add, jeq, ja = lambda d, s: ins(0xbf, d, s), lambda d, n: ins(0x07, d, imm=n), lambda d, n, off: ins(0x15, d, off=off, imm=n), lambda off: ins(0x05, off=off)
heap = lambda r: mov(r, 3) + ins(0x67, r, imm=32)
def loop(count, at, body):
    """for each of `count` entries of the list at `at` (both read from the head of the heap): body, with r9 on the entry"""
    n = len(body) // 8
    return load(8, 6, count) + load(9, 6, at) + jeq(8, 0, n + 2) + body + add(8, -1) + ja(-(n + 3))
def everything(syscall):
    writes = lambda n, at: loop(n, at, load(1, 9) + load(2, 9, 8) + store(1, 0, 2) + add(9, 16))
    return (copy(7, 2) + load(8, 2, -8) + load(3, 7) + jeq(3, 0, 2) + load(8, 7, 8) + copy(7, 3)          # orders come from the instruction, or from an account
        + heap(1) + copy(2, 7) + copy(3, 8) + call(murmur('sol_memcpy_')) + heap(6)
        + writes(16, 24) + loop(32, 40, load(1, 9) + load(2, 9, 8) + load(3, 9, 16) + mov(4, 0) + mov(5, 0) + call(murmur(syscall)) + add(9, 24)) + writes(48, 56)
        + load(2, 6, 72) + jeq(2, 0, 2) + load(1, 6, 64) + call(murmur('sol_set_return_data')) + load(0, 6, 80) + EXIT)
V2 = elf(everything('sol_invoke_signed_v2'))
class Orders:
    """the bytes that the program copies to its heap. add() gives the address that a thing will have there"""
    def __init__(o): o.b = bytearray(88); o.before, o.calls, o.after, o.back, o.code = [], [], [], (0, 0), 0
    def add(o, data, align=8): o.b += bytes(-len(o.b) % align); at = HEAP + len(o.b); o.b += data; return at
    def done(o):
        for i, l in ((16, o.before), (32, o.calls), (48, o.after)):
            if l: at = o.add(b''.join(u64(v % 2**64) for x in l for v in x)); o.b[i:i + 16] = u64(len(l)) + u64(at)
        o.b[64:80] = u64(o.back[0]) + u64(o.back[1]); o.b[80:88] = u64(o.code); return bytes(o.b)

# --- where the runtime puts the accounts of an instruction (ABI v1): list of (key, address of the flags) for each place
def layout(keys_sizes):
    at, seen, out = INPUT + 8, {}, []
    for k, n in keys_sizes:
        if k in seen: out.append(seen[k]); at += 8; continue
        seen[k] = at; out.append(at); at += 88 + n + SPARE; at += -at % 8 + 8
    return out                                                    # +8 key, +40 owner, +72 lamports, +80 length of the data, +88 data

# --- the actors
pick, chance = R.choice, lambda p: R.random() < p
owner = wallet()
def at_loader(loader):
    k = fresh('program')
    if loader == LOADER: return old_program(V2, owner)
    put(k, loader, V2, executable=True); return k
programs = [at_loader(LOADER) for _ in range(6)] + [at_loader(LOADER2) for _ in range(3)] + [at_loader(DEPRECATED)]
OLD_ABI = set(programs[9:])
size = {k: len(accounts[k][3]) for k in programs}
chain = (frame / 'accounts.idx').read_bytes()
for i in range(0, len(chain), 104):
    if chain[i:i + 32] in (SYSTEM, COMPUTE, STAKE, VOTE, ED, LOADER, LOADER2): size[chain[i:i + 32]] = struct.unpack_from('<I', chain, i + 88)[0]
def account(program, n=None): k = fresh('account'); n = pick([0, 1, 7, 8, 40, 200, 1000]) if n is None else n; put(k, program, R.randbytes(n), 10**9 + R.randrange(10**6)); size[k] = n; return k
def pda(program):
    """an address that only `program` can sign for, and its seeds"""
    while True:
        s = [R.randbytes(R.randrange(0, 33)) for _ in range(R.randrange(1, 4))]; k = sha(*s, program, b'ProgramDerivedAddress')
        if not on_curve(k): return k, s
def seeds_at(o, signers, align=8):
    """signers: list of lists of seeds. Layout as for the old call: slices of slices"""
    inner = [o.add(b''.join(u64(o.add(x, 1)) + u64(len(x)) for x in s), 8) for s in signers]
    return o.add(b''.join(u64(a) + u64(len(s)) for a, s in zip(inner, signers)), align)
meta = lambda i, w, s: struct.pack('<HBB', i & 0xffff, w & 255, s & 255)

def orders(program, places, depth, spoil):
    """places: (key, writable, signer) as the program gets them. Gives Orders with calls in them; `spoil`: chance that a call gets a mistake"""
    o = Orders(); where = layout([(k, size.get(k, 0)) for k, _, _ in places]); mine = [i for i, (k, w, _) in enumerate(places) if w and k in size and accounts[k][0] == program]
    for _ in range(pick([1, 1, 1, 2, 3])):
        kind = pick(['self', 'self', 'self', 'other', 'other', 'other', 'other', 'transfer', 'transfer', 'transfer', 'pay from a derived account', 'pay from a derived account', 'none', 'none'] + ['native'] * (spoil > 0 or chance(.3)))
        find = lambda p: next((i for i, x in enumerate(places) if x[0] == p), None)
        signers = []; target = None; metas = []; data = b''
        if kind in ('self', 'other', 'none'):
            here = [k for k, _, _ in places if k in programs]; target = (program if kind == 'self' and program in here else pick(here)) if here else program
            if target in OLD_ABI and chance(.6): target = program
            if not here and chance(.95): continue
            some = [i for i, x in enumerate(places) if x[0] not in programs]
            idx = [pick(some) for _ in range(pick([0, 1, 1, 2, 3, 3, 5, 9, 20]))] if some and chance(.6) else some[:]
            for i in idx: k, w, s = places[i]; metas.append([i, w and pick([1, 1, 1, 0]), s and pick([1, 1, 0])])
            if kind != 'none' and depth > 0:
                merged = {}
                for i, w, s in metas: a = merged.setdefault(places[i][0], [0, 0]); a[0] |= w; a[1] |= s
                data = orders(target, [(places[i][0], *merged[places[i][0]]) for i, _, _ in metas], depth - 1, spoil / 2).done()
            else: data = Orders().done() if chance(.93 - spoil / 3) else pick([b'', R.randbytes(R.randrange(0, 60))])
        elif kind == 'transfer':
            target = SYSTEM
            if find(SYSTEM) is None and chance(.95): continue
            a = [i for i, x in enumerate(places) if x[1] and x[2]]; b = [i for i, x in enumerate(places) if x[1]]
            if not a or not b: continue
            metas = [[pick(a), 1, 1], [pick(b), 1, 0]]; data = u32(2) + u64(pick([0, 1, 5000, 10**6] + [10**12] * (spoil > 0)))
        elif kind == 'pay from a derived account':
            target = SYSTEM
            if find(SYSTEM) is None and chance(.95): continue
            c = [i for i, x in enumerate(places) if x[1] and x[0] in derived_by.get(program, {})]; b = [i for i, x in enumerate(places) if x[1]]
            if not c: continue
            i = pick(c); signers = [derived_by[program][places[i][0]]]; metas = [[i, 1, 1], [pick(b), 1, 0]]; data = u32(2) + u64(pick([0, 1, 7777] + [10**12] * (spoil > 0)))
            if chance(.2): signers += [pda(program)[1] for _ in range(pick([1, 2, 15, 16]))]
        else:
            target = pick([k for k, _, _ in places if k in (COMPUTE, STAKE, VOTE, ED, LOADER, LOADER2, SYSTEM)] or [SYSTEM]); metas = [[R.randrange(max(1, len(places))), 0, 0] for _ in range(R.randrange(0, 4))]; data = pick([b'', u32(R.randrange(0, 12)), R.randbytes(R.randrange(0, 40))])
        # the mistakes
        n = len(places); count = len(metas); length = len(data); wrong = pick(range(24)) if chance(spoil) else -1
        if wrong == 0 and metas: pick(metas)[0] = pick([n, n + 1, n - 1, 255, 256, 65535, R.randrange(65536)])
        if wrong == 1 and metas: pick(metas)[1] = 1
        if wrong == 2 and metas: pick(metas)[2] = 1
        if wrong == 3 and metas: pick(metas)[pick([1, 2])] = pick([2, 3, 128, 255])
        if wrong == 4 and metas: m = pick(metas); m[1], m[2] = pick([1, 2, 255]), pick([1, 2, 255])
        if wrong == 5 and metas: metas += [list(pick(metas)) for _ in range(pick([1, 60, 125, 126, 127, 128]))]; metas = [list(m) for m in metas]
        if wrong == 6: target = pick([sha(b"nobody"), (places or [[owner]])[0][0], bytes(32), pick(programs)])
        list_at = o.add(b''.join(meta(*m) for m in metas) or b'\0', 4); count = len(metas); data_at = o.add(data or b'\0', pick([8, 1])); name_at = o.add(target, pick([8, 1]))
        if wrong == 7: list_at += pick([1, 2, 3])
        if wrong == 8: count = pick([count + 1, 255, 256, 257, 5000, 2**32, 2**62, 2**64 - 1, 128, 129])
        if wrong == 9: length = pick([length + 1, 10239, 10240, 10241, 2**32, 2**64 - 1, 1000])
        if wrong == 10: list_at = pick([0, INPUT, INPUT + 8, INPUT - 8, STACK, 1 << 32, HEAP + 32768 - 4, HEAP + 32768, 5 << 32, 2**64 - 8, INPUT + 96])
        if wrong == 11: data_at = pick([0, INPUT, INPUT + 16, STACK, 1 << 32, HEAP + 32760, 5 << 32, 2**64 - 1])
        if wrong == 12: name_at = pick([0, INPUT, INPUT + 16, STACK, 1 << 32, HEAP + 32760, 5 << 32, 2**64 - 1])
        ix = o.add(u64(name_at % 2**64) + u64(list_at % 2**64) + u64(count % 2**64) + u64(data_at % 2**64) + u64(length % 2**64), 8)
        if wrong == 13 and signers: s = pick(signers); s[0:0] = pick([[b'x' * 33], [b''] * 16, [b'']])
        if wrong == 14: signers = signers + [pick([[b'x' * 33], [b''] * 17, [b'a'], []])]
        sig = seeds_at(o, signers) if signers else pick([0, HEAP, 1]); many = len(signers)
        if wrong == 15: ix = pick([ix + 1, ix + 4, 0, INPUT, INPUT + 8, 1 << 32, STACK, HEAP + 32768 - 32, HEAP + 32768 - 40, 5 << 32, 2**64 - 8])
        if wrong == 16: sig = pick([sig + 1, 0, INPUT, 1 << 32, 5 << 32, HEAP + 32760, 2**64 - 1])
        if wrong == 17: many = pick([many + 1, 16, 17, 2**32, 2**64 - 1])
        # what the program does to its accounts before the call: allowed things, and forbidden ones
        if wrong in (18, 19, 20) and where:
            i = R.randrange(len(places)); w = where[i]; o.before.append(pick([(w + 72, R.randrange(10**9)), (w + 80, pick([0, size.get(places[i][0], 0) + 8, 10**7, 2**63])), (w + 40, R.getrandbits(64)), (w, R.getrandbits(64)), (w + 8, 1)]))
        if len(mine) > 1 and chance(.4):                          # move lamports between two accounts of its own: allowed
            a, b = R.sample(mine, 2); k, j = places[a][0], places[b][0]
            if k != j and not o.before: o.before += [(where[a] + 72, accounts[k][1] - 1000), (where[b] + 72, accounts[j][1] + 1000)]
        if o.before: seen.add('move')
        if mine and chance(.4): seen.add('grow'); i = pick(mine); n8 = size[places[i][0]]; o.before.append((where[i] + 80, max(0, n8 + pick([8, 100, -1, SPARE, SPARE + 1])))) if chance(.4) else n8 >= 8 and o.before.append((where[i] + 88, R.getrandbits(64)))
        o.calls.append((ix, sig, many)); seen.add(kind[:5] + ('-old' if target in OLD_ABI else '')); seen.add('by-old' if program in OLD_ABI else 'new')
    if mine and chance(.3): i = pick(mine); size[places[i][0]] >= 8 and o.after.append((where[i] + 88, R.getrandbits(64)))
    if where and chance(.8):
        seen.add('back'); i = R.randrange(len(where)); n = size.get(places[i][0], 0); o.back = pick([(where[i], 88), (where[i] + 72, 16), (where[i] + 88, min(n, 1000))]) if chance(.97) else (where[i] + pick([72, 40, 0, 80]), pick([8, 200, 1000]))     # what the caller sees of an account after the calls
    if chance(.05): o.code = pick([1, 2, 1 << 32, 26 << 32, 2**63])
    return o

derived_by, seen = {}, set()
for p in programs:
    for _ in range(2): k, s = pda(p); put(k, SYSTEM, b'', 10**9); size[k] = 0; derived_by.setdefault(p, {})[k] = s
blocks = [[] for _ in range(6)]
def one(b):
    w = wallet(); size[w] = 0; p = pick(programs) if chance(.3) else pick(programs[:9]); others = R.sample([x for x in programs if x != p], R.randrange(0, 4))
    named = [(w, 1)] + [(account(pick([p, p, p] + programs)), pick([1, 1, 1, 0])) for _ in range(R.randrange(0, 6) if chance(.85) else R.randrange(6, 50))] + [(k, 1) for k in derived_by[p] if chance(.4)] + [(x, 0) for x in [p, SYSTEM, *others] if chance(.9)] + [(pick([COMPUTE, STAKE, VOTE, ED, LOADER, LOADER2]), 0)] * chance(.2)
    if chance(.3): named += [pick(named) for _ in range(R.randrange(1, 4))]
    if chance(.3): R.shuffle(named)
    writable = {}
    for k, x in named: writable[k] = writable.get(k, 0) | x
    writable[w] = 1
    seen.clear(); spoil = pick([0, 0, .5, .8]); depth = pick([0, 1, 1, 2, 3, 5]); o = orders(p, [(k, writable[k], k == w) for k, _ in named], depth, spoil).done()
    steps = [(p, named, o)]
    if len(o) > pick([700, 700, 3000]) or chance(.1):                                # too much for a transaction: the orders lie in the last account
        if len(o) > 32000: return one(b)
        k = account(p, len(o)); accounts[k] = (p, accounts[k][1], False, o); more = named + [(k, 0)]; at = layout([(x, size.get(x, 0)) for x, _ in more])[-1]
        steps = [(p, more, u64(at + 88) + u64(len(o)))]
    if chance(.35): steps = [limit(pick([1_400_000, R.randrange(200, 6000), R.randrange(1000, 20000), R.randrange(200, 3000)]))] + steps
    names = {w, *(x for q, m, _ in steps for x in [q] + [y for y, _ in m])}
    if len(names) > 64 or 45 + 64 + 32 * len(names) + sum(6 + len(m) + len(d) for _, m, d in steps) > 4080 or max(len(m) for _, m, _ in steps) > 255: return one(b)
    blocks[b].append(('depth %d %s spoil %s' % (depth, ' '.join(sorted(seen)), spoil), w, steps))
for b in range(6):
    for _ in range(int(os.environ.get('MANY', 700))): one(b)
print(write(frame, to, blocks), 'transactions,', len(accounts), 'accounts')
