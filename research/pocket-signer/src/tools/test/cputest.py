#!/usr/bin/env python3
"""Second model of the SM83, written from the documented rules in another style (bit fields x/y/z, nibble arithmetic, a list of bus cycles),
compared with the emulator core (cpuflat = gb.c built with -DFLAT): registers, flags, memory and EVERY bus cycle.
usage: cputest.py ./cpuflat [random cases per opcode]"""
import sys, random, struct, subprocess

class M:  # one instruction on a small memory (dict)
    def __init__(s, reg, mem, ime):
        s.a, f, s.b, s.c, s.d, s.e, s.h, s.l, s.sp, s.pc = reg
        s.z, s.n, s.hf, s.cy = f >> 7 & 1, f >> 6 & 1, f >> 5 & 1, f >> 4 & 1
        s.mem = mem; s.log = []; s.ime = ime; s.state = 0
    # bus
    def r(s, a): a &= 0xFFFF; v = s.mem.get(a, 0); s.log.append((1, a, v)); return v
    def w(s, a, v): a &= 0xFFFF; s.mem[a] = v; s.log.append((2, a, v))
    def idle(s): s.log.append((0, 0, 0))
    def imm(s): v = s.r(s.pc); s.pc = (s.pc + 1) % 65536; return v
    def imm2(s): lo = s.imm(); return lo + 256 * s.imm()
    # register files by number
    def get(s, i): return s.r(s.h * 256 + s.l) if i == 6 else getattr(s, 'bcdehl?a'[i])
    def put(s, i, v):
        if i == 6: s.w(s.h * 256 + s.l, v)
        else: setattr(s, 'bcdehl?a'[i], v)
    def g16(s, p): return s.sp if p == 3 else getattr(s, 'bdh'[p]) * 256 + getattr(s, 'cel'[p])
    def p16(s, p, v):
        v %= 65536
        if p == 3: s.sp = v
        else: setattr(s, 'bdh'[p], v // 256); setattr(s, 'cel'[p], v % 256)
    def pushw(s, v):
        s.sp = (s.sp - 1) % 65536; s.w(s.sp, v // 256); s.sp = (s.sp - 1) % 65536; s.w(s.sp, v % 256)
    def popw(s):
        lo = s.r(s.sp); s.sp = (s.sp + 1) % 65536; hi = s.r(s.sp); s.sp = (s.sp + 1) % 65536; return lo + 256 * hi
    def cc(s, y): return [not s.z, s.z, not s.cy, s.cy][y & 3]
    def math(s, y, v):
        a = s.a
        if y in (0, 1):
            k = s.cy if y == 1 else 0
            s.hf = int(a % 16 + v % 16 + k >= 16); t = a + v + k; s.cy = int(t >= 256); s.a = t % 256; s.n = 0; s.z = int(s.a == 0)
        elif y in (2, 3, 7):
            k = s.cy if y == 3 else 0
            s.hf = int(a % 16 < v % 16 + k); s.cy = int(a < v + k); t = (a - v - k) % 256; s.n = 1; s.z = int(t == 0)
            if y != 7: s.a = t
        else:
            s.a = {4: a & v, 5: a ^ v, 6: a | v}[y]; s.z = int(s.a == 0); s.n = 0; s.hf = int(y == 4); s.cy = 0
    def shift(s, y, v):
        b = [v >> i & 1 for i in range(8)]  # b[0] = lowest
        if y == 0: out = b[7]; b = [b[7]] + b[:7]
        elif y == 1: out = b[0]; b = b[1:] + [b[0]]
        elif y == 2: out = b[7]; b = [s.cy] + b[:7]
        elif y == 3: out = b[0]; b = b[1:] + [s.cy]
        elif y == 4: out = b[7]; b = [0] + b[:7]
        elif y == 5: out = b[0]; b = b[1:] + [b[7]]
        elif y == 6: out = 0; b = b[4:] + b[:4]
        else: out = b[0]; b = b[1:] + [0]
        v = sum(x << i for i, x in enumerate(b)); s.cy = out; s.z = int(v == 0); s.n = s.hf = 0; return v
    def spplus(s):
        e = s.imm(); s.hf = int(s.sp % 16 + e % 16 > 15); s.cy = int(s.sp % 256 + e > 255); s.z = s.n = 0
        return (s.sp + (e - 256 if e > 127 else e)) % 65536
    def daa(s):
        """the documented table of the manual (N, C, high digit, H, low digit) -> correction"""
        hi, lo = s.a // 16, s.a % 16; cy = s.cy
        if not s.n:
            add = 0
            if s.hf or lo > 9: add += 0x06
            if cy or hi > 9 or (hi == 9 and lo > 9): add += 0x60; cy = 1
            s.a = (s.a + add) % 256
        else:
            s.a = (s.a - (0x06 if s.hf else 0) - (0x60 if cy else 0)) % 256
        s.cy = cy; s.hf = 0; s.z = int(s.a == 0)
    def step(s):
        op = s.imm(); x, y, z = op // 64, op // 8 % 8, op % 8; p, q = y // 2, y % 2
        if x == 1:
            if op == 0x76: s.state = 1
            else: s.put(y, s.get(z))
        elif x == 2: s.math(y, s.get(z))
        elif x == 0:
            if z == 0:
                if y == 0: pass
                elif y == 1: a = s.imm2(); s.w(a, s.sp % 256); s.w(a + 1, s.sp // 256)
                elif y == 2: s.imm(); s.state = 2
                else:
                    e = s.imm()
                    if y == 3 or s.cc(y - 4): s.idle(); s.pc = (s.pc + e - (256 if e > 127 else 0)) % 65536
            elif z == 1:
                if q == 0: s.p16(p, s.imm2())
                else:
                    a, b = s.g16(2), s.g16(p); s.idle(); s.hf = int(a % 4096 + b % 4096 > 4095); s.cy = int(a + b > 65535); s.n = 0; s.p16(2, a + b)
            elif z == 2:
                ad = s.g16(min(p, 2))
                if q: s.a = s.r(ad)
                else: s.w(ad, s.a)
                if p == 2: s.p16(2, ad + 1)
                if p == 3: s.p16(2, ad - 1)
            elif z == 3: s.idle(); s.p16(p, s.g16(p) + (-1 if q else 1))
            elif z == 4: v = s.get(y); s.hf = int(v % 16 == 15); v = (v + 1) % 256; s.z = int(v == 0); s.n = 0; s.put(y, v)
            elif z == 5: v = s.get(y); s.hf = int(v % 16 == 0); v = (v - 1) % 256; s.z = int(v == 0); s.n = 1; s.put(y, v)
            elif z == 6: s.put(y, s.imm())
            elif y < 4: s.a = s.shift(y, s.a); s.z = 0
            elif y == 4: s.daa()
            elif y == 5: s.a = 255 - s.a; s.n = s.hf = 1
            elif y == 6: s.cy = 1; s.n = s.hf = 0
            else: s.cy = 1 - s.cy; s.n = s.hf = 0
        else:
            if z == 0:
                if y < 4:
                    s.idle()
                    if s.cc(y): a = s.popw(); s.idle(); s.pc = a
                elif y == 4: a = s.imm(); s.w(0xFF00 + a, s.a)
                elif y == 6: a = s.imm(); s.a = s.r(0xFF00 + a)
                elif y == 5: v = s.spplus(); s.idle(); s.idle(); s.sp = v
                else: v = s.spplus(); s.idle(); s.p16(2, v)
            elif z == 1:
                if q == 0:
                    v = s.popw()
                    if p == 3: s.a = v // 256; s.z, s.n, s.hf, s.cy = v >> 7 & 1, v >> 6 & 1, v >> 5 & 1, v >> 4 & 1
                    else: s.p16(p, v)
                elif p < 2:
                    a = s.popw(); s.idle(); s.pc = a
                    if p == 1: s.ime = 1
                elif p == 2: s.pc = s.g16(2)
                else: s.idle(); s.sp = s.g16(2)
            elif z == 2:
                if y < 4:
                    a = s.imm2()
                    if s.cc(y): s.idle(); s.pc = a
                elif y == 4: s.w(0xFF00 + s.c, s.a)
                elif y == 6: s.a = s.r(0xFF00 + s.c)
                elif y == 5: a = s.imm2(); s.w(a, s.a)
                else: a = s.imm2(); s.a = s.r(a)
            elif z == 3 and y == 0: a = s.imm2(); s.idle(); s.pc = a
            elif z == 3 and y == 1:
                o = s.imm(); xx, yy, zz = o // 64, o // 8 % 8, o % 8; v = s.get(zz)
                if xx == 0: s.put(zz, s.shift(yy, v))
                elif xx == 1: s.z = 1 - (v >> yy & 1); s.n = 0; s.hf = 1
                elif xx == 2: s.put(zz, v - (v & 2 ** yy))
                else: s.put(zz, v | 2 ** yy)
            elif z == 3 and y == 6: s.ime = 0
            elif z == 3 and y == 7: s.ime = s.ime or 2
            elif z == 4 and y < 4:
                a = s.imm2()
                if s.cc(y): s.idle(); s.pushw(s.pc); s.pc = a
            elif z == 5 and q == 0:
                s.idle(); s.pushw((s.a * 256 + (s.z * 8 + s.n * 4 + s.hf * 2 + s.cy) * 16) if p == 3 else s.g16(p))
            elif z == 5 and p == 0: a = s.imm2(); s.idle(); s.pushw(s.pc); s.pc = a
            elif z == 6: s.math(y, s.imm())
            elif z == 7: s.idle(); s.pushw(s.pc); s.pc = y * 8
            else: s.state = 4; s.pc = (s.pc - 1) % 65536
    def out(s):
        return struct.pack('<6HBBB', s.a * 256 + (s.z * 8 + s.n * 4 + s.hf * 2 + s.cy) * 16, s.b * 256 + s.c, s.d * 256 + s.e, s.h * 256 + s.l, s.sp, s.pc,
                           s.ime, s.state, len(s.log)) + b''.join(struct.pack('<I', k << 24 | a << 8 | v) for k, a, v in s.log)

# documented machine cycles (not taken / taken) as a third opinion
CYC = '''1322112152 22112122311 '''  # kept short: the table below is what counts
T = [1,3,2,2,1,1,2,1,5,2,2,2,1,1,2,1, 2,3,2,2,1,1,2,1,3,2,2,2,1,1,2,1, 2,3,2,2,1,1,2,1,2,2,2,2,1,1,2,1, 2,3,2,2,3,3,3,1,2,2,2,2,1,1,2,1] \
  + ([1,1,1,1,1,1,2,1] * 6) + [2,2,2,2,2,2,1,2] + [1,1,1,1,1,1,2,1] + [1,1,1,1,1,1,2,1] * 8 \
  + [2,3,3,4,3,4,2,4,2,4,3,0,3,6,2,4, 2,3,3,0,3,4,2,4,2,4,3,0,3,0,2,4, 3,3,2,0,0,4,2,4,4,1,4,0,0,0,2,4, 3,3,2,1,0,4,2,4,3,2,4,1,0,0,2,4]
TAKEN = {**{o: 3 for o in (0x20, 0x28, 0x30, 0x38)}, **{o: 5 for o in (0xC0, 0xC8, 0xD0, 0xD8)}, **{o: 4 for o in (0xC2, 0xCA, 0xD2, 0xDA)}, **{o: 6 for o in (0xC4, 0xCC, 0xD4, 0xDC)}}

def main():
    exe = sys.argv[1]; per = int(sys.argv[2]) if len(sys.argv) > 2 else 300; rnd = random.Random(20261230)
    cnt = {}; total = [0, 0]
    def batch(gen, name):
        inp = []; want = []; meta = []
        for code, reg, ime, extra in gen:
            mem = {}
            for i, b in enumerate(code): mem[(reg[9] + i) & 0xFFFF] = b
            for a, v in extra: mem.setdefault(a & 0xFFFF, v)
            inp.append(struct.pack('<6HBB', reg[0] * 256 + reg[1], reg[2] * 256 + reg[3], reg[4] * 256 + reg[5], reg[6] * 256 + reg[7], reg[8], reg[9], ime, len(mem))
                       + b''.join(struct.pack('<HB', a, v) for a, v in mem.items()))
            # memory the case did not set keeps old bytes in the emulator: give the model every address it can touch
            m = M(reg, dict(mem), ime); m.step()
            for k, a, v in m.log:
                if k == 1 and a not in mem and not any(q[0] == 2 and q[1] == a for q in m.log): raise SystemExit('case reads an address that was not set %04X op %02X' % (a, code[0]))
            c = len(m.log); op = code[0]
            if op == 0xCB:
                z = code[1] & 7; t = 2 if z != 6 else 3 if code[1] >> 6 == 1 else 4; assert c == t, ('cycles CB', code[1], c)
            elif op != 0x10 and T[op]: assert c in (T[op], TAKEN.get(op, T[op])), ('cycles', hex(op), c, T[op])
            want.append(m.out()); meta.append((code, reg, ime))
        res = subprocess.run([exe], input=b''.join(inp), stdout=subprocess.PIPE, check=True).stdout
        w = b''.join(want); bad = 0
        if res != w:
            p = 0
            for i, x in enumerate(want):
                if res[p:p + len(x)] != x:
                    bad += 1
                    if bad <= 5: print('DIFF', name, meta[i], '\n  model', x.hex(' '), '\n  gb   ', res[p:p + len(x)].hex(' '))
                    if len(res) > p + 14: p += 15 + 4 * res[p + 14]
                    continue
                p += len(x)
        cnt[name] = (len(want), bad); total[0] += len(want); total[1] += bad
        print('%-34s %8d cases, %d different' % (name, len(want), bad)); sys.stdout.flush()
    edge = [0, 1, 0x0F, 0x10, 0x7F, 0x80, 0xFF, 0xFE, 0x99, 0x9A, 0x90]
    rb = lambda: rnd.choice(edge) if rnd.random() < .35 else rnd.randrange(256)
    def reg():
        pc = rnd.choice([0xFFFE, 0xFFFF, 0, 0x7FFF, 0xC0FD, 0xC0FF]) if rnd.random() < .1 else rnd.randrange(65536)
        sp = rnd.choice([0, 1, 0xFFFF, 0xFFFE, 0x0FFF, 0x100]) if rnd.random() < .1 else rnd.randrange(65536)
        return [rb(), rnd.randrange(16) * 16, rb(), rb(), rb(), rb(), rb(), rb(), sp, pc]
    def extras(r, code):
        n = code[1] + 256 * code[2]; h = r[6] * 256 + r[7]
        return [(a, rb()) for a in (r[9] + 1, r[9] + 2, h, r[2] * 256 + r[3], r[4] * 256 + r[5], r[8], r[8] + 1, n, 0xFF00 + r[3], 0xFF00 + code[1])]
    def rnds(cb):
        for op in range(256):
            for _ in range(per):
                r = reg(); code = [0xCB, op, rb()] if cb else [op, rb(), rb()]
                if op == 0xCB and not cb: continue
                yield code, r, rnd.randrange(2), extras(r, code)
    batch(rnds(False), 'every opcode, random states'); batch(rnds(True), 'every CB opcode, random states')
    def full_alu(y):
        for c in (0, 16):
            for a in range(256):
                for v in range(256): yield [0xC6 | y << 3, v], [a, c, 0, 0, 0, 0, 0, 0, 0, 0x100], 0, ()
    for y, n in enumerate('add adc sub sbc and xor or cp'.split()): batch(full_alu(y), 'all A x operand x carry: ' + n)
    batch((([0x27], [a, f * 16, 0, 0, 0, 0, 0, 0, 0, 0x100], 0, ()) for a in range(256) for f in range(16)), 'DAA, all A x flags')
    batch((([o], [a, f * 16, 0, 0, 0, 0, 0, 0, 0, 0x100], 0, ()) for o in (7, 15, 23, 31, 0x2F, 0x37, 0x3F, 0x3C, 0x3D) for a in range(256) for f in range(16)), 'one-byte A instructions, all A x flags')
    batch((([0xCB, o], [a, f * 16, 0, 0, 0, 0, 0, 0, 0, 0x100], 0, ()) for o in range(7, 256, 8) for a in range(256) for f in (0, 1, 15)), 'CB on A, all A')
    batch((([o, e], [0, 0xF0, 0, 0, 0, 0, 0, 0, (hi << 8 | lo) & 0xFFFF, 0x4000], 0, ()) for o in (0xE8, 0xF8) for e in range(256) for lo in range(256) for hi in (rnd.choice((0, 0xFF, 0x7F, 0xCF)),)), 'SP+e8, all low bytes x e8')
    def hl():
        for _ in range(100000):
            r = reg(); yield [rnd.choice((9, 0x19, 0x29, 0x39))], [r[0], r[1]] + r[2:9] + [0x100], 0, ()
    batch(hl(), 'ADD HL,rr random')
    def bcd():  # digits added and subtracted: the decimal result must be right, checked against integers
        for x in range(100):
            for y in range(100):
                for sub in (0, 1):
                    m = M([x // 10 * 16 + x % 10, 0, 0, 0, 0, 0, 0, 0, 0, 0x100], {0x100: 0xD6 if sub else 0xC6, 0x101: y // 10 * 16 + y % 10, 0x102: 0x27}, 0); m.step(); f = (m.z * 8 + m.n * 4 + m.hf * 2 + m.cy) * 16
                    a0 = m.a; m.step(); t = (x - y if sub else x + y); assert m.a == t % 100 // 10 * 16 + t % 10 and m.cy == (t < 0 or t > 99), (x, y, sub)
                    yield [0x27], [a0, f, 0, 0, 0, 0, 0, 0, 0, 0x102], 0, ()
    batch(bcd(), 'decimal add/sub + DAA vs integers')
    print('TOTAL %d cases, %d different (registers, flags, IME, every bus cycle: kind, address, value)' % tuple(total)); sys.exit(total[1] > 0)
main()
