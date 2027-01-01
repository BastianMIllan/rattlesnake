# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# genrun.py FRAME TO SEED NEST_V0.so NEST_V3.so : a window of programs that call programs, for the comparison of two engines (SIMD-0268 eight levels of calls, 0582 the early look at the number
# of instructions, 0596 96 accounts in a transaction of version 1, 0683 r3 to r5 at the start of a program). WIDE=1: transactions with more than 64 accounts, too
import os, sys
from pathlib import Path
import lab
from lab import *
old_kind = lab.transaction
def transaction(payer, steps, blockhash):
    if len({payer, *(x for p, m, _ in steps for x in [p] + [y for y, _ in m])}) <= 35:
        t = old_kind(payer, steps, blockhash)
        if len(t) <= 1232: return t
    return version1(payer, steps, blockhash)
lab.transaction = transaction
frame, to, seed = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]); start(seed); R = lab.R; pick, chance = R.choice, lambda p: R.random() < p
LOADERS = {'v3': LOADER, 'v2': from58('BPFLoader2111111111111111111111111111111111'), 'v1': from58('BPFLoader1111111111111111111111111111111111')}
def program(file, loader):
    if loader == 'v3': return old_program(file, wallet())
    k = fresh('program'); put(k, LOADERS[loader], file, executable=True); return k
def show(more=b''):    # hands out what stands in r1 to r5 at the start
    t = ins(0xb7, 6, imm=3) + ins(0x67, 6, imm=32)
    for r in range(1, 6): t += ins(0x7b, 6, r, 8 * (r - 1))
    return elf(t + more + ins(0xbf, 1, 6) + mov(2, 40) + call(murmur('sol_set_return_data')) + mov(0, 0) + EXIT)
# looks through r4 at the address of the first account, when there is one: only good while SIMD-0683 is on
follow = ins(0x15, 5, off=5, imm=0) + ins(0x79, 7, 4, 0) + ins(0x79, 8, 7, 8) + ins(0x7b, 6, 8, 32) + ins(0x79, 9, 7, 80) + ins(0x7b, 6, 9, 24)
nests = [program(Path(sys.argv[4 + i % 2]).read_bytes(), l) for i, l in enumerate(['v3', 'v3', 'v3', 'v3', 'v2', 'v2', 'v3', 'v3', 'v3', 'v3'])]
shows = [program(show(), l) for l in ('v3', 'v2', 'v1')] + [program(show(follow), 'v3')]
data = [fresh('data') for _ in range(6)]
for i, k in enumerate(data): put(k, nests[i % 3], bytes(pick([0, 1, 100, 10240])))
wide, many = os.environ.get('WIDE'), int(os.environ.get('MANY', 120))
blocks = [[] for _ in range(6)]; level = lambda times, which, flags=0, work=0: bytes([times, which, flags, work])
def place(metas, k): return next(i for i, (x, _) in enumerate(metas) if x == k)
for b in range(6):
    for _ in range(many):
        w = wallet(); kind = pick(['deep', 'deep', 'deep', 'long', 'long', 'long', 'registers', 'registers', 'wide', 'wide']); units = [limit(pick([1_400_000] * 5 + [R.randrange(2000, 60000)]))]
        if kind == 'deep':        # a chain of calls: the same program again and again, or one after the other, or back to an earlier one (not allowed)
            depth = pick([1, 2, 3, 3, 4, 4, 5, 6, 7, 8, 8, 9, 10]); way = pick(['self', 'self', 'chain', 'chain', 'back']); first = pick(nests); chain = [first]
            for i in range(depth): chain.append(first if way == 'self' else R.sample([n for n in nests if n not in chain] or nests, 1)[0] if way == 'chain' or i % 3 else pick(chain))
            mark = pick(range(1, depth + 1)) if chance(.7) else None; mine = fresh('data')   # one level writes into an account of its own: that stays in the state if all goes well
            if mark: put(mine, chain[mark], bytes(100))
            metas = [(mine if mark else pick(data), 1)] * (1 if mark else chance(.4)) + [(k, 0) for k in dict.fromkeys(chain)] + [(x, 0) for x in R.sample(shows, 1)]; d = b''
            for i in range(depth): d += level(1 if chance(.9) else 2, place(metas, chain[i + 1]), pick([1, 1, 1, 0, 33, 16, 17]) | (2 if mark and i and chain[i] == chain[mark] and i == mark else 0) | (4 if chance(.03) else 0), pick([0, 0, 3, 100]))
            if mark == depth: d += level(0, 0, 2)
            elif chance(.4): d += level(1, len(metas) - 1, 1)
            blocks[b].append(('deep %d %s' % (depth, way), w, units + [(first, metas, d)]))
        elif kind == 'long':      # around 64 instructions altogether
            tops = pick([1, 2, 5, 30, 50, 60, 61, 62, 63, 64]); left = max(0, 64 - tops) + pick([-1, 0, 0, 1, 1, 2, 5]); p = pick(nests); mine = fresh('data'); put(mine, p, bytes(8)); metas = [(mine, 1), (p, 0)]; steps = []; calls = max(0, left); where = pick(['first', 'last', 'anywhere'])
            plan = [0] * tops
            while calls > 0:
                i = 0 if where == 'first' else tops - 1 if where == 'last' else R.randrange(tops); n = min(calls, pick([1, 2, 7, 60])); plan[i] += n; calls -= n
            for n in plan:
                if n == 0: steps.append((p, metas, b'') if chance(.7) else (p, metas, level(0, 1, pick([1, 2, 4 if chance(.05) else 1]))))
                elif n % 2 == 0 and chance(.5): steps.append((p, metas, level(n // 2, 1, 1) + level(1, 1, 3) + level(0, 0, 2)))
                else: steps.append((p, metas, level(min(n, 255), 1, 1, pick([0, 9])) + level(0, 0, pick([0, 2]))))
            blocks[b].append(('long %d top, %d calls, %s' % (tops, left, where), w, ([] if tops > 63 else units if chance(.15) else [limit(1_400_000)]) + steps))
        elif kind == 'registers':
            p = pick(shows); more = [(pick(data), 1) if chance(.4) else (pick(nests), 0) for _ in range(pick([0, 0, 1, 2, 5, 20]))]; extra = R.randbytes(pick([0, 1, 7, 8, 100, 700]))
            if chance(.5): blocks[b].append(('registers', w, units + [(p, more, extra)]))
            else: n = pick(nests); metas = more + [(p, 0), (n, 0)]; blocks[b].append(('registers from inside', w, units + [(n, metas, level(1, len(more) + (0 if p not in [k for k, _ in more] else place(more, p)) if p not in [k for k, _ in more] else place(more, p), 1) + extra)]))
        else:                     # many accounts
            n = pick([30, 50, 60, 61] + ([62, 63, 70, 80, 90, 93, 93] if wide else [])); p = pick(nests); some = [fresh('account') for _ in range(n)]
            for k in some[:n // 2]: put(k, SYSTEM, b'', 10**7)
            metas = [(p, 0)] + [(k, i % 3 == 0) for i, k in enumerate(some)]
            blocks[b].append(('wide %d' % (n + 2), w, units + [(p, metas, pick([b'', level(1, 0, 1), level(1, 0, 1) + level(1, 0, 1), level(3, 0)]))]))
for x in blocks: R.shuffle(x)
print(write(frame, to, blocks), 'transactions,', len(accounts), 'accounts')
