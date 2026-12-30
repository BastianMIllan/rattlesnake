# Buying and selling, every instruction chosen one by one, without a compiler. ../build.sh puts them into the one file, behind the compiler's part (open, add, remove, paying out the two fees). The program starts here:
# a purchase has 5 or 6 accounts and a sale has 3. Everything else jumps to the very first instruction of the compiler's part, with the registers as Solana hands them over to a program (r2 and r3 are 0 again,
# and nothing has been written).
# The payment comes in front, as an instruction of its own in the same transaction (SOL to the pool, or coins to the vault): what is there above the books was paid just now.
#   1 buy : accounts [pool w, vault w, receiver's coin account w, authority, token program (, mint: only for Token-2022)], data: 1, least coins (u64)
#   2 sell: accounts [pool w, vault, receiver of the SOL w], data: 2, least lamports (u64)
# Refused: vaults and coin accounts of other sizes than 165 (classic) or 170 bytes (Token-2022), and very large numbers. Coins are counted in their smallest units here:
#   both:      2^50 lamports (1,125,899 SOL) or more in a pool when the long division is needed, or paid at once
#   sale:      with 2^50 units or more in the vault: from 274 SOL (2^38 lamports) in the pool on, sales of 2^42 units or more; from 4,398 SOL (2^42) on, every sale; and a sale of 2^50 units or more always
#   purchase:  from 4,398 SOL on, with 2^52 units or more in the pool
import hashlib, struct, os, json

# ---- a small assembler for sBPF v3 and the ELF file around it
ALU = dict(add=0, sub=1, mul=2, div=3, or_=4, and_=5, lsh=6, rsh=7, mod=9, xor=10, mov=11)
JMP = dict(jeq=1, jgt=2, jge=3, jset=4, jne=5, jsgt=6, jsge=7, jlt=10, jle=11, jslt=12, jsle=13)
SIZE = {1: 0x10, 2: 0x08, 4: 0x00, 8: 0x18}
class R(int): pass
r0, r1, r2, r3, r4, r5, r6, r7, r8, r9, r10 = [R(i) for i in range(11)]
def murmur(name):  # the number of a system call
    d, h, m = name.encode(), 0, 0xffffffff
    for i in range(0, len(d) - len(d) % 4, 4):
        k = int.from_bytes(d[i:i+4], 'little') * 0xcc9e2d51 & m; k = (k << 15 | k >> 17) & m; h ^= k * 0x1b873593 & m; h = (h << 13 | h >> 19) & m; h = (h * 5 + 0xe6546b64) & m
    t = d[len(d) - len(d) % 4:]
    if t: k = int.from_bytes(t, 'little') * 0xcc9e2d51 & m; k = (k << 15 | k >> 17) & m; h ^= k * 0x1b873593 & m
    h ^= len(d); h ^= h >> 16; h = h * 0x85ebca6b & m; h ^= h >> 13; h = h * 0xc2b2ae35 & m; return h ^ h >> 16
class Asm:
    def __init__(s): s.code, s.labels, s.n, s.notes = [], {}, 0, []
    def new(s, name='l'): s.n += 1; return f'{name}.{s.n}'
    def at(s, label): assert label not in s.labels, label; s.labels[label] = len(s.code)
    def put(s, op, dst=0, src=0, off=0, imm=0, text=''): s.code.append([op, dst, src, off, imm]); s.notes.append(text)
    def __getattr__(s, name):
        if name in ALU:
            def f(d, x):
                if isinstance(x, R): s.put(ALU[name] << 4 | 0x0f, d, x, 0, 0, f'{name} r{int(d)}, r{int(x)}')
                else: assert -2**31 <= x < 2**31, x; s.put(ALU[name] << 4 | 0x07, d, 0, 0, x, f'{name} r{int(d)}, {x}')
            return f
        if name in JMP:
            def f(d, x, label):
                if isinstance(x, R): s.put(JMP[name] << 4 | 0x0d, d, x, label, 0, f'{name} r{int(d)}, r{int(x)}, {label}')
                else: assert -2**31 <= x < 2**31, x; s.put(JMP[name] << 4 | 0x05, d, 0, label, x, f'{name} r{int(d)}, {x}, {label}')
            return f
        raise AttributeError(name)
    def ld(s, d, b, off, size=8): s.put(0x61 | SIZE[size], d, b, off, 0, f'ldx{size} r{int(d)}, [r{int(b)}+{off}]')
    def st(s, b, off, v, size=8): s.put(0x63 | SIZE[size], b, v, off, 0, f'stx{size} [r{int(b)}+{off}], r{int(v)}')
    def lddw(s, d, x): s.put(0x18, d, 0, 0, struct.unpack('<i', struct.pack('<I', x & 0xffffffff))[0], f'lddw r{int(d)}, {x:#x}'); s.put(0, 0, 0, 0, struct.unpack('<i', struct.pack('<I', x >> 32))[0], '')
    def ja(s, label): s.put(0x05, 0, 0, label, 0, f'ja {label}')
    def sys(s, name): s.put(0x85, 0, 0, 0, struct.unpack('<i', struct.pack('<I', murmur(name)))[0], f'syscall {name}')
    def exit(s): s.put(0x95, text='exit')
    def bytes(s):
        o = b''
        for i, (op, d, r, off, imm) in enumerate(s.code):
            if isinstance(off, str): off = s.labels[off] - i - 1
            o += struct.pack('<BBhi', op, d | r << 4, off, imm)
        return o
    def listing(s):
        at = {}
        for k, v in s.labels.items(): at.setdefault(v, []).append(k)
        return '\n'.join(''.join(f'{k}:\n' for k in at.get(i, [])) + (f'  {i:4} {t}' if t else f'  {i:4} .') for i, t in enumerate(s.notes)) + '\n'
def elf(ro, code, start=0):  # read-only data at address 0, code at 1 << 32, start = the number of the first instruction that runs; no sections
    ro += bytes(-len(ro) % 8); a, b = 64 + 2 * 56, 1 << 32
    h = b'\x7fELF\x02\x01\x01' + bytes(9) + struct.pack('<HHIQQQIHHHHHH', 3, 247, 1, b + 8 * start, 64, 0, 3, 64, 56, 2, 64, 0, 0)
    return h + struct.pack('<IIQQQQQQ', 1, 4, a, 0, 0, len(ro), len(ro), 8) + struct.pack('<IIQQQQQQ', 1, 1, a + len(ro), b, b, len(code), len(code), 8) + ro + code

# ---- addresses
HERE = os.path.dirname(os.path.abspath(__file__)); A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def un58(s):
    n = 0
    for c in s: n = n * 58 + A58.index(c)
    return n.to_bytes(32, 'big')
def b58(b):
    n, o = int.from_bytes(b, 'big'), ''
    while n: n, x = divmod(n, 58); o = A58[x] + o
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + o
def on_curve(b):
    p = 2**255 - 19; y = int.from_bytes(b, 'little') & (1 << 255) - 1; d = -121665 * pow(121666, -1, p) % p; u, v = (y * y - 1) % p, (d * y * y + 1) % p; x = u * pow(v, -1, p) % p
    return x == 0 or pow(x, (p - 1) // 2, p) == 1
def authority(program):
    for bump in range(255, -1, -1):
        k = hashlib.sha256(b'authority' + bytes([bump]) + program + b'ProgramDerivedAddress').digest()
        if not on_curve(k): return k, bump
CONFIG = json.load(open(HERE + '/config.json', encoding='utf8')); PROGRAM = un58(CONFIG['program'])
AUTH, BUMP = authority(PROGRAM); TOKEN, TOKEN22 = un58('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA'), un58('TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb')

# ---- where things are. An account takes 88 bytes, its data, 10,240 spare bytes, filled up to 8, and 8 more
INPUT, TOP = 4 << 32, (2 << 32) + 4096   # TOP = r10, the memory above it belongs to the program too (sBPF v3 has no gaps between the frames)
def after(at, size): return at + 88 + (size + 7 & ~7) + 10240 + 8
KEY, OWNER, LAMPORTS, LEN, DATA = 8, 40, 72, 80, 88
A0 = 8; A1 = after(A0, 256); P = A0 + DATA
X, Y, FP, FC, DEPOSIT, VAULT, MINT, F1, F2, F3, DEC = P + 8, P + 16, P + 24, P + 32, P + 48, P + 64, P + 96, P + 160, P + 168, P + 176, P + 184
AMOUNT = A1 + DATA + 64

# ---- the constants: what the call needs is ready made, because all addresses are known
ro = b''
def const(b):
    global ro
    ro += bytes(-len(ro) % 8); at = len(ro); ro += b; return at
def info(at, size): return struct.pack('<QQQQQQQ', INPUT + at + KEY, INPUT + at + LAMPORTS, size, INPUT + at + DATA, INPUT + at + OWNER, 0, 0)
def meta(at, w, s): return struct.pack('<QBB6x', at, w, s)
const(bytes(8))  # nothing at address 0
c2, c3 = after(A1, 165), after(after(A1, 165), 165)
t2 = after(A1, 170); t3 = after(t2, 170); t4 = after(t3, 0); t5 = after(t4, 36)
SEED = const(b'authority' + bytes([BUMP])); SEEDS = const(struct.pack('<QQ', SEED, 10)); SIGNERS = const(struct.pack('<QQ', SEEDS, 1)); ATOKEN, ATOKEN22, AAUTH = const(TOKEN), const(TOKEN22), const(AUTH)
METAS = const(meta(INPUT + VAULT, 1, 0) + meta(INPUT + c2 + KEY, 1, 0) + meta(AAUTH, 0, 1))
METAS22 = const(meta(INPUT + VAULT, 1, 0) + meta(INPUT + MINT, 0, 0) + meta(INPUT + t2 + KEY, 1, 0) + meta(AAUTH, 0, 1))
# the block that gets copied to r10 in one go (Solana wants the accounts' descriptions in memory that can be written): the call itself, the accounts' descriptions, the call's first data byte
INFOS, D3, D4 = 40, 40 + 3 * 56, 40 + 4 * 56
COPY = const(struct.pack('<QQQQQ', ATOKEN, METAS, 3, TOP + D3, 9) + info(A1, 165) + info(c2, 165) + info(c3, 0) + b'\x03')
COPY22 = const(struct.pack('<QQQQQ', ATOKEN22, METAS22, 4, TOP + D4, 10) + info(A1, 170) + info(t5, 0) + info(t2, 170) + info(t3, 0) + b'\x0c')
# the refusals: number of accounts; length of the data; first byte of the data; not the pool's vault; less in the vault than the books say; nothing left for the trader; less than the least; numbers too large; an account of another size, or the same one twice
E_COUNT, E_LENGTH, E_TAG, E_VAULT, E_PAID, E_ZERO, E_LEAST, E_BIG, E_SIZE = range(1, 10)

def program():
    a = Asm(); errors = set()
    def err(n): errors.add(n); return f'error{n}'
    def head(tag): a.ld(r3, r2, -8); a.jne(r3, 9, err(E_LENGTH)); a.ld(r3, r2, 0, 1); a.jne(r3, tag, err(E_TAG))

    def fee(d, x): a.mul(d, x); a.add(d, 9999); a.div(d, 10000)   # a part of x in 1/10,000, rounded up

    def by_digits(q, x, y, d, m, t, u):   # q = floor(x * y / d) for x at most d, d below 2^50, y below 2^52: long division with four digits of 13 bits of y, m = what is left
        a.mov(m, y); a.rsh(m, 39); a.mul(m, x); a.mov(q, m); a.div(q, d); a.mod(m, d)
        for n in (26, 13, 0):
            a.mov(t, y); a.rsh(t, n) if n else None; a.and_(t, 8191); a.mul(t, x); a.lsh(m, 13); a.add(m, t); a.mov(u, m); a.div(u, d); a.mod(m, d); a.lsh(q, 13); a.add(q, u)

    def buy(kind):
        head(1); a.ld(r3, r1, A1 + KEY); a.ld(r4, r1, VAULT); a.jne(r3, r4, err(E_VAULT)); big, mid, large, done = [a.new(x) for x in ('big', 'mid', 'large', 'bought')]
        # the vault and the receiver's account: two different ones (the loader writes 255 in front of an account that it hasn't written before), both of the usual size
        size = 170 if kind else 165
        for at in (A1, after(A1, size)): a.ld(r3, r1, at, 1); a.jne(r3, 255, err(E_SIZE)); a.ld(r3, r1, at + LEN); a.jne(r3, size, err(E_SIZE))
        # what was paid just now: r3; it's compared with 2^34 lamports, a number that r1 holds anyway. A pool that owes more than it has can't be there, it would be a huge number here
        a.ld(r3, r1, A0 + LAMPORTS); a.ld(r4, r1, DEPOSIT); a.sub(r3, r4); a.ld(r4, r1, X); a.sub(r3, r4); a.ld(r5, r1, FP); a.sub(r3, r5); a.ld(r6, r1, FC); a.sub(r3, r6)
        a.jge(r3, r1, big)
        def fees():  # r9 = the net, r0 = LP fee; both other fees are written; r4 = X + net = D, r5 = Y
            a.ld(r0, r1, F1); a.ld(r7, r1, F2); a.add(r0, r7); a.ld(r8, r1, F3); a.add(r0, r8); a.add(r0, 10000)
            a.mov(r9, r3); a.mul(r9, 10000); a.div(r9, r0)
            a.ld(r0, r1, F1); fee(r0, r9); fee(r7, r9); fee(r8, r9)
            a.sub(r3, r0); a.sub(r3, r7); a.sub(r3, r8); a.add(r5, r7); a.st(r1, FP, r5); a.add(r6, r8); a.st(r1, FC, r6)
            ok = a.new('fits'); a.jsge(r3, r9, ok); a.mov(r9, r3); a.jslt(r9, 1, err(E_ZERO)); a.at(ok)
            a.add(r4, r9); a.ld(r5, r1, Y)
        fees()
        # tokens out = floor(Y * net / D) in r3. q = (floor(Y / 2^20) * net / D) * 2^20 is at most the result; what is left, Y * net - q * D, is below D * 2^20 + 2^20 * net, so below 2^64:
        # the product modulo 2^64 gives it exactly, and one more division gives the rest of the result
        a.lddw(r6, 2**44 - 2**34); a.jgt(r4, r6, mid)                # D up to 17,575 SOL
        a.mov(r3, r5); a.rsh(r3, 20); a.jge(r3, 2**30, mid)          # Y below 2^50; net is below 2^34
        a.mul(r3, r9); a.div(r3, r4); a.lsh(r3, 20)
        a.mul(r9, r5); a.mov(r6, r3); a.mul(r6, r4); a.sub(r9, r6); a.div(r9, r4); a.add(r3, r9)
        a.at(done)
        a.jeq(r3, 0, err(E_ZERO)); a.ld(r2, r2, 1); a.jlt(r3, r2, err(E_LEAST))
        a.add(r4, r0); a.st(r1, X, r4); a.sub(r5, r3); a.st(r1, Y, r5)
        n = D4 if kind else D3; a.st(r10, n + 1, r3)
        if kind: a.ld(r9, r1, DEC, 1); a.st(r10, n + 9, r9, 1); a.add(r1, t5 + LEN); a.ld(r8, r1, 0)   # an offset has 16 bits only, so one more
        a.sys('sol_log_64_')                                         # 0x400000000, least, tokens out, X, Y
        def copy(): a.mov(r1, r10); a.mov(r2, COPY22 if kind else COPY); a.mov(r3, n + 1); a.sys('sol_memcpy_')
        def call(): a.lddw(r2, TOP + INFOS); a.mov(r3, 4 if kind else 3); a.mov(r4, SIGNERS); a.mov(r5, 1); a.sys('sol_invoke_signed_c'); a.exit()
        copy()
        if kind: a.st(r10, INFOS + 56 + 16, r8)
        call()                                                       # r1 is still r10: a system call leaves r1 to r5 as they are
        # ---- more SOL
        a.at(big); a.mov(r0, r3); a.rsh(r0, 50); a.jne(r0, 0, err(E_BIG)); fees()   # refused: more than a million SOL in one trade, or a pool that owes more than it has
        a.at(mid); a.lddw(r3, 2**42); a.jge(r4, r3, large)          # D below 4,398 SOL, any Y: Y * net = (Y / D) * D * net + (Y mod D) * net, the net in two parts of 21 bits
        a.mov(r6, r5); a.div(r6, r4); a.mul(r6, r9); a.mov(r7, r5); a.mod(r7, r4); a.mov(r3, r9); a.rsh(r3, 21); a.mul(r3, r7); a.div(r3, r4); a.lsh(r3, 21); a.mul(r7, r9); a.mov(r8, r3); a.mul(r8, r4); a.sub(r7, r8); a.div(r7, r4)
        a.add(r3, r7); a.add(r3, r6); a.ja(done)
        a.at(large); a.mov(r6, r4); a.rsh(r6, 50); a.jne(r6, 0, err(E_BIG)); a.mov(r6, r5); a.rsh(r6, 52); a.jne(r6, 0, err(E_BIG)); by_digits(r3, r9, r5, r4, r6, r7, r8); a.ja(done)

    def sell():
        head(2); slow, large, done = a.new('slow'), a.new('large'), a.new('sold')
        for i in range(0, 32, 8): a.ld(r3, r1, A1 + KEY + i); a.ld(r4, r1, VAULT + i); a.jne(r3, r4, err(E_VAULT))
        a.ld(r5, r1, AMOUNT); a.ld(r7, r1, AMOUNT); a.ld(r6, r1, Y); a.sub(r7, r6); a.st(r1, Y, r5); a.ld(r4, r1, X)   # r5 = D = Y + paid, r7 = paid, r4 = X
        # SOL out = floor(X * paid / D) in r3. q = floor(paid / 2^24) * X / (floor(D / 2^24) + 1) is at most the result, and X * paid - q * D < 2^24 * X * 2 + D < 2^64, so again the product modulo 2^64 is enough
        a.ld(r6, r1, AMOUNT + 3)                                     # D / 2^24 straight out of the memory; the bytes behind the amount are 0 as long as the vault has no delegate
        a.lddw(r9, 2**38); a.jge(r4, r9, slow); a.jge(r6, r9, slow)  # X below 274 SOL, D below 2^62
        a.mov(r3, r7); a.rsh(r3, 24); a.jge(r3, 2**26, slow)         # paid below 2^50; a vault with less than Y would be a huge number here
        a.add(r6, 1); a.mul(r3, r4); a.div(r3, r6)
        a.mul(r7, r4); a.mov(r6, r3); a.mul(r6, r5); a.sub(r7, r6); a.div(r7, r5); a.add(r3, r7)
        a.at(done)
        a.ld(r6, r1, F1); fee(r6, r3); a.ld(r7, r1, F2); fee(r7, r3); a.ld(r8, r1, F3); fee(r8, r3)
        a.sub(r3, r6); a.sub(r4, r3); a.st(r1, X, r4); a.sub(r3, r7); a.sub(r3, r8)
        a.jslt(r3, 1, err(E_ZERO)); a.ld(r2, r2, 1); a.jlt(r3, r2, err(E_LEAST))
        for at, f in ((FP, r7), (FC, r8)): a.ld(r6, r1, at); a.add(r6, f); a.st(r1, at, r6)
        a.ld(r6, r1, A0 + LAMPORTS); a.sub(r6, r3); a.st(r1, A0 + LAMPORTS, r6)
        a.ld(r6, r1, A1 + LEN); l170 = a.new('l170'); a.jne(r6, 165, l170)
        def give(b, at): a.ld(r6, b, at + LAMPORTS); a.add(r6, r3); a.st(b, at + LAMPORTS, r6); a.sys('sol_log_64_'); a.exit()   # 0x400000000, least, SOL out, X, Y
        give(r1, after(A1, 165)); a.at(l170); a.jne(r6, 170, err(E_SIZE)); give(r1, after(A1, 170))
        a.at(slow); a.jgt(r7, r5, err(E_PAID))                       # less in the vault than Y
        a.lddw(r9, 2**42); a.jge(r4, r9, large); a.jge(r7, r9, large); a.mov(r6, r5); a.rsh(r6, 62); a.jne(r6, 0, err(E_BIG))   # the same with 2^20: X below 4,398 SOL
        a.mov(r6, r5); a.rsh(r6, 20); a.add(r6, 1); a.mov(r3, r7); a.rsh(r3, 20); a.mul(r3, r4); a.div(r3, r6)
        a.mul(r7, r4); a.mov(r6, r3); a.mul(r6, r5); a.sub(r7, r6); a.div(r7, r5); a.add(r3, r7); a.ja(done)
        a.at(large); a.mov(r6, r5); a.rsh(r6, 50); a.jne(r6, 0, err(E_BIG)); a.mov(r6, r4); a.rsh(r6, 50); a.jne(r6, 0, err(E_BIG)); by_digits(r3, r7, r4, r5, r6, r8, r9); a.ja(done)

    not5 = 'six'
    a.ld(r3, r1, 0); a.jeq(r3, 3, 'sell'); a.jne(r3, 5, not5); buy(0)
    a.at(not5); a.jne(r3, 6, 'rest'); err(E_COUNT); buy(1)
    a.at('sell'); sell()
    for n in sorted(errors): a.at(f'error{n}'); a.mov(r0, n); a.exit()
    # everything that has another number of accounts: never a buy or a sell. r2 = the data of the instruction (Solana puts its address there)
    a.at('rest'); a.ld(r3, r2, 0, 1); a.jeq(r3, 1, 'error1'); a.jeq(r3, 2, 'error1'); a.mov(r2, 0); a.mov(r3, 0); a.ja(START)
    return a
START = 'the first instruction of the compiler\'s part'
assert murmur('sol_invoke_signed_c') == 2720767109 and murmur('sol_log_64_') == 1546269048
