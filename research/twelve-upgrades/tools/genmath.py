# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# genmath.py FRAME TO SEED : a window of calls of the two new kinds of arithmetic, for the comparison of two engines (SIMD-0529 big modular exponentiation, SIMD-0565 the curve secp256r1).
# A program makes one or two system calls with the registers that its instruction data names, and hands out what comes back: the number in r0 and a piece of its heap
import os, sys
from pathlib import Path
import lab
from lab import *
old_kind = lab.transaction
def transaction(payer, steps, blockhash):
    t = old_kind(payer, steps, blockhash); return t if len(t) <= 1232 else version1(payer, steps, blockhash)
lab.transaction = transaction
frame, to, seed = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]); start(seed); R = lab.R; pick, chance = R.choice, lambda p: R.random() < p
INPUT, HEAP, STACK = 4 << 32, 3 << 32, 2 << 32; DATA = INPUT + 16; HEAD = 96
# data: for each of two calls r1 to r5 and the length of what is handed out (48 bytes), then whatever the calls read. r0 goes to the heap at 0, results are written from heap + 8 on
def program_of(names):
    t = ins(0xbf, 6, 1) + mov(7, 3) + ins(0x67, 7, imm=32)
    for n, name in enumerate(names):
        t += b''.join(ins(0x79, r, 6, 16 + 48 * n + 8 * (r - 1)) for r in range(1, 6)) + call(murmur(name)) + ins(0x7b, 7, 0, 0)
        t += ins(0xbf, 1, 7) + ins(0x79, 2, 6, 16 + 48 * n + 40) + call(murmur('sol_set_return_data'))
    return elf(t + mov(0, 0) + EXIT)
LOADER2, LOADER1 = from58('BPFLoader2111111111111111111111111111111111'), from58('BPFLoader1111111111111111111111111111111111')
def program(names, loader):
    if loader == LOADER: return old_program(program_of(names), wallet())
    k = fresh('program'); put(k, loader, program_of(names), executable=True); return k
CALLS = {'modexp': 'sol_big_mod_exp', 'op': 'sol_curve_group_op', 'msm': 'sol_curve_multiscalar_mul', 'valid': 'sol_curve_validate_point', 'decompress': 'sol_curve_decompress'}
programs = {(a, b): [program([CALLS[a]] + ([CALLS[b]] if b else []), l) for l in (LOADER, LOADER, LOADER2, LOADER1)] for a, b in [(c, None) for c in CALLS] + [('decompress', 'op'), ('op', 'msm'), ('modexp', 'modexp'), ('op', 'valid')]}
# the curve, with plain whole numbers
p = 2**256 - 2**224 + 2**192 + 2**96 - 1; n = 0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551; B = 0x5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b
G = (0x6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296, 0x4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5)
def add(a, b):
    if a is None: return b
    if b is None: return a
    if a[0] == b[0] and (a[1] + b[1]) % p == 0: return None
    s = (3 * a[0] * a[0] - 3) * pow(2 * a[1], -1, p) if a == b else (b[1] - a[1]) * pow(b[0] - a[0], -1, p)
    x = (s * s - a[0] - b[0]) % p; return x, (s * (a[0] - x) - a[1]) % p
def times(k, a):
    r = None
    while k:
        if k & 1: r = add(r, a)
        a = add(a, a); k >>= 1
    return r
points = [times(R.randrange(1, n), G) for _ in range(24)] + [G, times(2, G), times(n - 1, G)]
num = lambda v, big, size=32: (v % 2**(8 * size)).to_bytes(size, 'big' if big else 'little')
def point(big):       # mostly a good one
    q = pick(points); how = R.random()
    if how < .72: return num(q[0], big) + num(q[1], big)
    if how < .8: return bytes(64)
    if how < .84: return num(q[0], big) + num(p - q[1], big)
    if how < .87: return num(q[0], big) + num(q[1] ^ 1 << R.randrange(256), big)
    if how < .90: return num(q[0], not big) + num(q[1], not big)
    if how < .93: return pick([num(p, big) + num(0, big), num(0, big) + num(p, big), num(p, big) * 2, num(p + 5, big) + num(q[1], big), num(0, big) + num(1, big), num(1, big) + num(0, big)])
    if how < .96: x = next(x for x in range(1, 99) if pow(x**3 - 3 * x + B, (p - 1) // 2, p) == 1); y = pow(x**3 - 3 * x + B, (p + 1) // 4, p); return num(x + p * chance(.6), big) + num(y, big)   # x + p fits into 32 bytes, too: the same point, written in a forbidden way
    if how < .98: y = pow(B, (p + 1) // 4, p); return num(0, big) + num(pick([y, p - y]), big)
    return pick([b'\xff' * 64, R.randbytes(64)])
def scalar(big): return num(pick([R.randrange(n)] * 9 + [0, 1, 2, n - 1, n, n + 1, 2**256 - 1, p, R.getrandbits(128), R.getrandbits(256)]), big)
def compressed(big):
    q = pick(points); how = R.random(); sign = bytes([2 + (q[1] & 1)])
    if how < .7: return sign + num(q[0], big)
    if how < .8: return bytes([pick([2, 3])]) + num(R.randrange(p), big)
    if how < .88: return bytes([pick([0, 1, 4, 5, 6, 7, 0x42, 0x82, 255])]) + num(q[0], big)
    if how < .94: return bytes([pick([2, 3])]) + num(pick([p, p + 1, p + 5, 2**256 - 1, 0, 1, 2, 3, 4, 5]), big)
    return pick([bytes(33), R.randbytes(33), sign + num(q[0], not big)])
class Args:           # what the calls read: placed behind the head, each thing at its own address
    def __init__(self): self.b = bytearray(HEAD); self.regs = []
    def add(self, d, align=1):
        self.b += bytes(-len(self.b) % align); a = DATA + len(self.b); self.b += d; return a
    def go(self, *r, out=72): r = (list(r) + [R.getrandbits(64) if chance(.1) else 0] * 5)[:5]; self.regs.append(r + [out])
    def done(self): return b''.join(u64(x % 2**64) for r in (self.regs + [[0] * 5 + [8]])[:2] for x in r) + bytes(self.b[HEAD:])
BAD = lambda: pick([0, 1, 1 << 32, STACK, INPUT - 8, HEAP + 32768, HEAP + 32760, 5 << 32, 2**64 - 1, 2**64 - 64, INPUT + 10**6])
NUMBER = lambda size: pick([R.randbytes(size)] * 5 + [bytes(size), b'\xff' * size, (b'\1' + bytes(size))[:size], bytes(max(0, size - 1)) + b'\1' * (size > 0), (R.randbytes(size // 2) + bytes(size))[:size]])
def modexp(a, room):
    wrong = pick(range(16)) if chance(.35) else -1; big = pick([0, 0, 1]); lens = [pick([0, 1, 2, 3, 7, 8, 9, 16, 31, 32, 33, 40, 48, 64, 65] + [96, 127, 128, 129, 200, 255, 256, 257, 384, 511, 512] * big) for _ in range(3)]
    lens[2] = max(1, lens[2])
    while sum(lens) > room: i = lens.index(max(lens)); lens[i] = max(1, lens[i] // 2)
    base, exponent, modulus = (NUMBER(l) for l in lens); how = R.random()
    if how < .2: exponent = b'\1' + bytes(pick([0, 0, 1, 31, 32, 40]))
    elif how < .4: exponent = b'\1\0\1' + bytes(pick([0, 0, 1, 29, 30, 60]))
    elif how < .45: exponent = bytes(pick([0, 1, 32, 33, 50]))
    if chance(.93): modulus = bytes([modulus[0] | 1]) + modulus[1:]; modulus = b'\3' + modulus[1:] if int.from_bytes(modulus, 'little') == 1 and chance(.9) else modulus
    if len(base) + len(exponent) + len(modulus) > room: exponent = exponent[:8]
    at = [a.add(base), a.add(exponent), a.add(modulus)]; size = [len(base), len(exponent), len(modulus)]; result = HEAP + 8; out = 8 + len(modulus)
    if wrong == 0: size[pick([0, 1, 2])] = pick([513, 512, 1024, 2**32, 2**63, 2**64 - 1])
    if wrong == 1: size[2] = 0
    if wrong == 2: at[pick([0, 1, 2])] = BAD()
    if wrong == 3: i = pick([0, 1, 2]); at[i] = BAD(); size[i] = 0
    if wrong == 4: result = BAD()
    if wrong == 5: at[pick([0, 1, 2])] = 2**64 - 1 - R.randrange(40)
    if wrong == 6: at[0] = at[2]; size[0] = size[2]
    if wrong == 7: a.b += bytes(8); at[0] = HEAP + 8; size[0] = pick([8, 100, 512])
    if wrong == 11: result = pick(at)
    record = b''.join(u64(x % 2**64) for x, y in zip(at, size) for x in (x, y)); where = a.add(record, 8)
    if wrong == 8: where = pick([where + 1, where + 4, where - 8, BAD()])
    if wrong == 9: result = where + pick([0, 8, 40])
    if wrong == 10: where = HEAP + 32768 - pick([48, 47, 40, 8])
    a.go(where, result, out=min(out, 1024))
def ids(): big = chance(.5); return big, pick([7 | 0x80 * big] * 30 + [7, 0x87, 6, 0x86, 8, 0x88, 2, 3, 0x107, 2**32 + 7, 2**63 + 7])
def curve(a, kind, room):
    big, curve_id = ids(); wrong = pick(range(8)) if chance(.2) else -1; result = HEAP + 8
    if kind == 'valid': x = a.add(point(big), pick([1, 8])); regs = [curve_id, x, pick([0, HEAP + 8, BAD()])]; out = 72
    if kind == 'decompress': x = a.add(compressed(big), pick([1, 8])); regs = [curve_id, x, result]; out = 72
    if kind == 'op':
        op = pick([0, 0, 1, 1, 2, 2, 2] * 5 + [3, 4, 2**32, 2**64 - 1]); l = point(big) if op != 2 else scalar(big); r = point(big)
        if op < 2 and chance(.2): r = l
        if op < 2 and chance(.1) and len(l) == 64: r = l[:32] + num(p - int.from_bytes(l[32:], 'big' if big else 'little'), big)
        if op == 2 and chance(.04): l, r = r, l
        regs = [curve_id, op, a.add(l, pick([1, 8])), a.add(r, pick([1, 8])), result]; out = 72
    if kind == 'msm':
        m = pick([0, 1, 1, 2, 2, 3, 4, 5, 8, 9]); m = min(m if chance(.7) else R.randrange(41), (room - 8) // 96); good = chance(.6); S = [num(R.randrange(n), big) if good else scalar(big) for _ in range(m)]; Q = []
        for _ in range(m): q = pick(points); Q.append(num(q[0], big) + num(q[1], big) if good and chance(.95) else bytes(64) if good else point(big))
        if m == 2 and chance(.3): Q[1] = Q[0]; S[1] = num(-int.from_bytes(S[0], 'big' if big else 'little') % n, big)
        regs = [curve_id, a.add(b''.join(S), pick([1, 8])), a.add(b''.join(Q), pick([1, 8])), m, result]; out = 72
        if chance(.12): regs[1:4] = [HEAP + 64, HEAP + 64, pick([1, 30, 100, 365, 366, 367, 368, 369, 400, 510])]           # many times nothing: the heap is empty
        if wrong == 0: regs[3] = pick([m + 1, 511, 512, 513, 2**32, 2**58, 2**63, 2**64 - 1])
    if wrong in (1, 2): i = R.randrange(1, len(regs)); regs[i] = BAD() if kind != 'msm' or i != 3 else regs[i]
    if wrong == 3 and kind != 'valid': regs[-1] = regs[1 if kind != 'op' else 2]                     # the result over an input
    if wrong == 4 and kind != 'valid': regs[-1] = regs[1 if kind != 'op' else 3] + pick([1, 8, 32])
    a.go(*regs, out=out)
blocks = [[] for _ in range(6)]; many = int(os.environ.get('MANY', 200)); only = os.environ.get('ONLY', '').split()
for b in range(6):
    for _ in range(many):
        w = wallet(); first = pick(['modexp', 'modexp', 'op', 'op', 'msm', 'valid', 'decompress']) if not only else pick(only); second = pick([None, None, None] + [y for x, y in programs if x == first and y]); q = pick(programs[first, second]); a = Args(); room = pick([900, 900, 3300]) // (2 if second else 1)
        for kind in (first, second): kind and (modexp(a, room) if kind == 'modexp' else curve(a, kind, room))
        units = pick(([1_400_000] if chance(.06) else [180_000]) * 9 + [R.randrange(300, 12000), R.randrange(300, 60000)]); blocks[b].append((' '.join(filter(None, (first, second))), w, [limit(units), (q, [], a.done())]))
print(write(frame, to, blocks), 'transactions,', len(accounts), 'accounts')
