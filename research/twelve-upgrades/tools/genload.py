# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# genload.py FRAME TO SEED FORWARD.so : a window of deployments, for the comparison of two engines (SIMD-0648 long instruction data, 0684 programdata that already has money, 0685 no ExtendProgram)
# FORWARD.so hands its accounts and data on to the first account: the same instruction from inside a program
import os, sys
from pathlib import Path
import lab
from lab import *
STAKE = from58('Stake11111111111111111111111111111111111111')
def buffer(file, authority): k = fresh('buffer'); put(k, LOADER, u32(1) + b'\1' + authority + file, 10**9 + rent(len(file))); return k
def empty_program(): k = fresh('program'); put(k, LOADER, bytes(36)); return k
def deploy(payer, prog, buf, size): return (LOADER, [(payer, 1), (derived(prog), 1), (prog, 1), (buf, 1), (RENT, 0), (CLOCK, 0), (SYSTEM, 0), (payer, 1)], u32(2) + u64(size))
def upgrade(payer, prog, buf): return (LOADER, [(derived(prog), 1), (prog, 1), (buf, 1), (payer, 1), (RENT, 0), (CLOCK, 0), (payer, 1)], u32(3))
def extend(payer, prog, more): return (LOADER, [(derived(prog), 1), (prog, 1), (SYSTEM, 0), (payer, 1)], u32(6) + u32(more))
def freeze(payer, prog, other): return (LOADER, [(derived(prog), 1), (payer, 1)] + ([(other, 0)] if other else []), u32(4))
def close(payer, prog, to): return (LOADER, [(derived(prog), 1), (to, 1), (payer, 1), (prog, 1)], u32(5))
old_kind = lab.transaction
def transaction(payer, steps, blockhash):
    if len({payer, *(x for p, m, _ in steps for x in [p] + [y for y, _ in m])}) <= 35:
        t = old_kind(payer, steps, blockhash)
        if len(t) <= 1232: return t
    return version1(payer, steps, blockhash)
lab.transaction = transaction
frame, to, seed = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]); start(seed); R = lab.R
forward = old_program(Path(sys.argv[4]).read_bytes(), wallet())
OK = elf(lab.OK)
pick, chance = R.choice, lambda p: R.random() < p
SIZE = lambda: pick([1, 16, 500, 1100, 1214, 1215, 1216, 1217, 1218, 1232, 1233, 1500, 2500, 3500, 3700, R.randrange(1, 3700)])
blocks = [[] for _ in range(6)]; many = int(os.environ.get('MANY', 100))
def bare(size, authority):
    k = fresh('buffer'); put(k, LOADER, u32(1) + b'\1' + authority + bytes(size), 10**9 + rent(size + 37)); return k
def add(b, what, w, step, may_forward=True):
    """the instruction as it is, or from inside a program"""
    p, metas, data = step; inside = may_forward and chance(.35); units = [limit(pick([1_400_000] * 6 + [R.randrange(1000, 6000)]))]
    if inside: step = (forward, [(p, 0)] + metas, data)
    n = len(set([w, p] + [k for k, _ in metas]))
    if 200 + 32 * n + len(metas) + len(data) > 4000: return
    blocks[b].append((what + (' inside' if inside else ''), w, units + [step]))
def tail(data): return data + (R.randbytes(pick([1, 8, 1100, 1220, 1228, 1229, 1300, 3000])) if chance(.25) else b'')
for b in range(6):
    for _ in range(many):
        w = wallet(); kind = pick(['write', 'write', 'write', 'write', 'money', 'money', 'money', 'extend', 'extend', 'extend checked', 'other'])
        if kind == 'write':
            n = SIZE(); room = pick([n, n, n + 100, 4000, max(n - 1, 0)]); buf = bare(room, w if chance(.9) else wallet()); at = pick([0, 0, 0, room - n, R.randrange(0, 50), 2**32 - 1]); at = max(at, 0)
            said = n if chance(.88) else pick([0, max(n - 1, 0), n + 1, 2**32, 2**63, 2**64 - 1]); data = u32(1) + u32(at) + u64(said) + R.randbytes(n) + (b'' if chance(.85) else R.randbytes(pick([1, 40, 1200])))
            if chance(.03): data = data[:R.randrange(4, 16)]
            add(b, 'write %d' % n, w, (LOADER, [(buf, 1), (w, 0)], data))
        elif kind == 'money':
            prog = empty_program(); file = OK; size = len(file) + pick([0, 0, 100, 5000, 20000]); need = rent(size + 45); has = pick([0, 0, 1, 890880, need // 2, need - 1, need, need + 1, 2 * need, 5 * 10**9])
            pd = derived(prog)
            if has: put(pd, SYSTEM if chance(.92) else pick([LOADER, STAKE]), b'' if chance(.93) else bytes(pick([1, 45, size + 45])), has)
            payer = w
            add(b, 'deploy, programdata has %s' % ('nothing' if not has else 'less' if has < need else 'enough' if has == need else 'more'), w, (LOADER, deploy(w, prog, buffer(file, w), size)[1], tail(deploy(w, prog, bytes(32), size)[2])))
            if chance(.5) and b < 5: blocks[b + 1].append(('use it', wallet(), [(prog, [], b'')]))
        elif kind == 'extend':
            prog = old_program(OK, w); more = pick([0, 1, 100, 10239, 10240, 10240, 20000, 10 * 1024 * 1024, 2**32 - 1]); step = extend(w, prog, more)
            if chance(.1): step = (step[0], step[1][:pick([1, 2, 3])], step[2])
            add(b, 'extend', w, (step[0], step[1], tail(step[2])))
            if chance(.4) and b < 5: blocks[b + 1].append(('use it', wallet(), [(prog, [], b'')]))
        elif kind == 'extend checked':
            prog = old_program(OK, w); more = pick([0, 100, 10240, 10240, 20000]); who = w if chance(.85) else wallet()
            add(b, 'extend checked', w, (LOADER, [(derived(prog), 1), (prog, 1), (w, 0)] + ([(SYSTEM, 0), (w, 1)] if chance(.9) else []) if who == w else [(derived(prog), 1), (prog, 1), (who, 0), (SYSTEM, 0), (w, 1)], tail(u32(9) + u32(more))))
        else:
            prog = old_program(OK, w); step = pick([lambda: upgrade(w, prog, buffer(OK, w)), lambda: freeze(w, prog, None), lambda: freeze(w, prog, wallet()), lambda: close(w, prog, wallet()), lambda: (LOADER, [(bare(500, w), 1), (w, 0)], u32(pick([0, 7, 8, 10, 11, 255, 2**32 - 1])))])()
            add(b, 'other', w, (step[0], step[1], tail(step[2])))
for b in blocks: R.shuffle(b)
print(write(frame, to, blocks), 'transactions,', len(accounts), 'accounts')
