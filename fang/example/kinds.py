#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""kinds.py FILE ANSWERS [CHANGES] [--all] : what the accepted changes are. FILE is a program of this folder, ANSWERS the file that
`check FILE --every ANSWERS ...` or `check FILE --list CHANGES ANSWERS ...` has written, or the output of `--try`. Needs objdump.

Two kinds are told by the place alone: the filling in front of the code, and the guess of a memory check. For every other
accepted change this script runs the code around it twice, once as it was and once changed, in a small model of the processor
in Python that shares nothing with the checker or with Fang. It begins with random numbers in all registers and in the memory,
24 times, and looks where the two runs are in the same state again:

  same      behind the changed instruction, whatever the registers hold: it is another way to write the same instruction
  values    behind the changed instruction, with the numbers that are in the registers when the code comes there
  unused    later, on every way that the code can take, and until then no store, no jump and no address was different: the
            instruction makes a value that nothing uses
  room      a memory check asks for as many bytes as before, but from a lower or higher address on, and still for all that the
            accesses behind it touch
  handover  a jump to the other one of the two shared routines `slow` and `finish`. Both give the run to the interpreter, in front
            of the same instruction and with the same registers: the first for some steps, the second to the end
  OPEN      none of these. Nobody has explained this change yet, and the exit status is 1

For `same` and `values` the flags may differ, if nothing reads them. This is a look from outside and no proof. --all lists every changed instruction."""
import collections, hashlib, os, random, re, struct, subprocess, sys, tempfile

M64 = (1 << 64) - 1
NAMES = "rax rcx rdx rbx rsp rbp rsi rdi r8 r9 r10 r11 r12 r13 r14 r15".split()
REGS = {}
for i, n in enumerate(NAMES):
    REGS[n] = (i, 8)
    if i < 8: REGS["e" + n[1:]] = (i, 4); REGS[n[1:]] = (i, 2); REGS[n[1:3].rstrip("x") + "l" if i < 4 else n[1:] + "l"] = (i, 1)
    else: REGS[n + "d"] = (i, 4); REGS[n + "w"] = (i, 2); REGS[n + "b"] = (i, 1)
SIZES = {"BYTE": 1, "WORD": 2, "DWORD": 4, "QWORD": 8}
JUMPS = "o no b ae e ne be a s ns p np l ge le g".split()


def program(path):
    b = open(path, "rb").read()
    assert b[:8] == b"fangprog", path + ": this is not a program file of this example"
    distance, = struct.unpack_from("<Q", b, 24)
    size, = struct.unpack_from("<I", b, 48)
    code = b[4096:4096 + size]
    at = 4096 + size
    lists = []
    for width in (8, 1, 8, 8, 12, 8, 8, 8, 4, 20):  # the lists of README.md
        n, = struct.unpack_from("<I", b, at)
        lists.append((at + 4, n))
        at += 4 + width * n
    assert at == len(b)
    enters, blocks = lists[6], lists[9]
    c = open(os.path.join(os.path.dirname(path), "shared.bin"), "rb").read()
    assert c[:8] == b"fangshar"
    size, = struct.unpack_from("<I", c, 100)
    return code, (c[4096:4096 + size], distance, (struct.unpack_from("<I", c, 48)[0], struct.unpack_from("<I", c, 56)[0])), [struct.unpack_from("<II", b, enters[0] + 8 * i)[1] for i in range(enters[1])], [struct.unpack_from("<5I", b, blocks[0] + 20 * i) for i in range(blocks[1])]


def disassemble(code, start=0):
    with tempfile.NamedTemporaryFile() as f:
        f.write(code)
        f.flush()
        out = subprocess.run(["objdump", "-D", "-z", "-w", "-b", "binary", "-m", "i386:x86-64", "-M", "intel", "--start-address=%d" % start, f.name],
                             capture_output=True, text=True, check=True).stdout
    for l in out.splitlines():
        m = re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t?(.*)", l)
        if m: yield int(m[1], 16), bytes.fromhex(m[2]), re.sub(r"\s+", " ", m[3]).strip()


class Unknown(Exception): pass


class State:
    """registers, memory and flags; numbers that nobody has written are random, and the same in both runs"""
    def __init__(s, seed):
        r = random.Random(seed)
        small = [0, 1, 2, 7, 0x80000000, 0xffffffff, 1 << 63, M64]
        s.seed, s.r, s.m, s.f, s.did = seed, [r.choice(small) if r.random() < .15 else r.getrandbits(64) for _ in range(16)], {}, (0, 0, 8), []
        s.r[4] = 0x7000_0000_0000 + 8 * r.getrandbits(20); s.r[7] = 0x6000_0000_0000 + 64 * r.getrandbits(20)
    def copy(s):
        t = State.__new__(State); t.seed, t.r, t.m, t.f, t.did = s.seed, list(s.r), dict(s.m), s.f, []; return t
    def memory(s): return {a: v for a, v in s.m.items() if not s.r[4] - 256 <= a < s.r[4]}  # what lies below the stack is gone
    def same(s, t): return s.r == t.r and s.f == t.f and s.memory() == t.memory()
    def load(s, a, n):
        out = 0
        for i in range(n):
            x = a + i & M64
            if x not in s.m: s.m[x] = hashlib.blake2b(struct.pack("<QQ", x, s.seed & M64), digest_size=1).digest()[0]
            out |= s.m[x] << 8 * i
        return out
    def store(s, a, n, v):
        s.did.append(("store", a & M64, n, v & (1 << 8 * n) - 1))
        for i in range(n): s.m[a + i & M64] = v >> 8 * i & 255


def operand(t):
    """('r', number, size), ('i', value), or ('m', size, base, index, scale, distance)"""
    t = t.strip()
    if t in REGS: return ("r",) + REGS[t]
    m = re.fullmatch(r"(?:(\w+) PTR )?(?:ds:)?\[(.*)\]", t)
    if m:
        base = index = None; scale = 1; far = 0
        for sign, x in re.findall(r"([+-]?)([^+-]+)", m[2]):
            if "*" in x: index, scale = REGS[x.split("*")[0]][0] if x.split("*")[0] in REGS else None, int(x.split("*")[1])
            elif x in REGS: base = REGS[x][0]
            elif x.startswith("0x"): far += int(x, 16) * (-1 if sign == "-" else 1)
            else: raise Unknown(t)
        return ("m", SIZES.get(m[1], 0), base, index, scale, far)
    if re.fullmatch(r"-?(0x)?[0-9a-f]+", t): return ("i", int(t, 16))
    raise Unknown(t)


def address(s, o): return (s.r[o[2]] if o[2] is not None else 0) + (s.r[o[3]] * o[4] if o[3] is not None else 0) + o[5] & M64
def width(o, other): return o[2] if o[0] == "r" else o[1] if o[0] == "m" and o[1] else other[2] if other and other[0] == "r" else 0


def get(s, o, n):
    if o[0] == "i": return o[1] & (1 << 8 * n) - 1
    if o[0] == "r": return s.r[o[1]] & (1 << 8 * n) - 1
    a = address(s, o); s.did.append(("load", a, n)); return s.load(a, n)


def put(s, o, n, v):
    v &= (1 << 8 * n) - 1
    if o[0] == "m": return s.store(address(s, o), n, v)
    s.r[o[1]] = v if n >= 4 else s.r[o[1]] & ~((1 << 8 * n) - 1) | v


def sign(v, n): return v - (1 << 8 * n) if v >> 8 * n - 1 & 1 else v


def flags(a, b, r, n, op):
    """carry, zero, sign, overflow, parity"""
    top = 8 * n - 1; mask = (1 << 8 * n) - 1; w = r & mask
    if op == "sub": c, o = a < b, (a ^ b) & (a ^ w)
    elif op == "add": c, o = r > mask, (a ^ w) & (b ^ w)
    else: c, o = False, 0
    return bool(c), w == 0, bool(w >> top & 1), bool(o >> top & 1), bin(w & 255).count("1") % 2 == 0


def taken(s, cc):
    if len(s.f) != 5: return ("not set", s.f)
    c, z, n, o, p = s.f; k = JUMPS.index({"nb": "ae", "z": "e", "nz": "ne", "nae": "b", "nbe": "a", "na": "be"}.get(cc, cc))
    return [o, c, z, c or z, n, p, n != o, z or n != o][k // 2] != bool(k & 1)


def bend(s, text, cc, jumps, strict):
    """The code goes on only if the comparison `text` comes out in one way. Gives its first number, wherever it stands, a value for which it does.
    `strict`: not if it is a small number that another register holds, too, because that may be another number"""
    word, _, rest = re.sub(r"^(rex\S*|ds) ", "", text).partition(" ")
    if word not in ("cmp", "test"): return False
    o = [operand(x) for x in rest.split(",")]; n = width(o[0], o[1]); mask = (1 << 8 * n) - 1; x, y = get(s, o[0], n), get(s, o[1], n); r = random.Random(x ^ y)
    if strict and x < 256 and sum(s.r[i] & mask == x for i in range(16)) > (o[0][0] != "m"): return False
    for new in (y, 0, 1, y - 1, y + 1, r.randrange(y + 1), r.randrange(y, mask + 1), 1 << 8 * n - 1, mask):
        t = s.copy(); t.f = s.f; new &= mask
        for i in range(16):
            if i not in (4, 5, 7) and t.r[i] & mask == x: t.r[i] = t.r[i] & ~mask | new
        if o[0][0] == "m": put(t, o[0], n, new)
        for a in list(t.m):
            if x > 255 and all(a + i & M64 in t.m for i in range(n)) and t.load(a, n) == x: t.store(a, n, new)
        step(t, text)
        if taken(t, cc) == jumps: s.r, s.m, s.f = t.r, t.m, t.f; return True
    return False


OPS = {"add": lambda a, b: a + b, "sub": lambda a, b: a - b, "cmp": lambda a, b: a - b, "xor": lambda a, b: a ^ b, "or": lambda a, b: a | b, "and": lambda a, b: a & b, "test": lambda a, b: a & b}


def step(s, text):
    """one instruction that goes on to the next one"""
    word, _, rest = re.sub(r"^(rex\S*|ds|es|cs|ss) ", "", text).partition(" "); o = [operand(x) for x in rest.split(",")] if rest else []
    if word in ("nop",): return
    if word in OPS:
        n = width(o[0], o[1]); a = get(s, o[0], n); b = get(s, o[1], n); r = OPS[word](a, b)
        kind = {"cmp": "sub", "add": "add", "sub": "sub"}.get(word, "bits"); s.f = flags(a, b, r, n, kind)
        if word not in ("cmp", "test"): put(s, o[0], n, r)
    elif word in ("mov", "movabs"): n = width(o[0], o[1]); put(s, o[0], n, get(s, o[1], n))
    elif word == "movzx": put(s, o[0], o[0][2], get(s, o[1], width(o[1], None)))
    elif word in ("movsxd", "movsx"): n = width(o[1], None); put(s, o[0], o[0][2], sign(get(s, o[1], n), n))
    elif word == "lea": put(s, o[0], o[0][2], address(s, o[1]))
    elif word in ("shl", "shr", "sar", "sal"):
        n = width(o[0], None); a = get(s, o[0], n); by = (1 if len(o) == 1 else get(s, o[1], 1)) & (63 if n == 8 else 31)
        r = a << by if word in ("shl", "sal") else a >> by if word == "shr" else sign(a, n) >> by
        if by: s.f = flags(a, by, r & (1 << 8 * n) - 1, n, "bits")
        put(s, o[0], n, r)
    elif word in ("shlx", "shrx", "sarx"):
        n = o[0][2]; a = get(s, o[1], n); by = get(s, o[2], n) & (63 if n == 8 else 31); put(s, o[0], n, a << by if word == "shlx" else a >> by if word == "shrx" else sign(a, n) >> by)
    elif word == "rorx": n = o[0][2]; a = get(s, o[1], n); by = o[2][1] & 8 * n - 1; put(s, o[0], n, a >> by | a << 8 * n - by)
    elif word == "neg": n = width(o[0], None); a = get(s, o[0], n); put(s, o[0], n, -a); s.f = flags(0, a, -a, n, "sub")
    elif word == "not": n = width(o[0], None); put(s, o[0], n, ~get(s, o[0], n))
    elif word == "bswap": n = o[0][2]; put(s, o[0], n, int.from_bytes(get(s, o[0], n).to_bytes(n, "little"), "big"))
    elif word == "imul" and len(o) > 1: n = o[0][2]; a, b = o[-2:]; r = sign(get(s, a, n), n) * sign(get(s, b, n), n); put(s, o[0], n, r); s.f = flags(0, 0, r & (1 << 8 * n) - 1, n, "bits")
    elif word == "div":
        n = width(o[0], None); by = get(s, o[0], n); a = (s.r[2] & (1 << 8 * n) - 1) << 8 * n | s.r[0] & (1 << 8 * n) - 1
        s.did.append(("div", by == 0 or a // by >> 8 * n != 0))
        if not s.did[-1][1]: put(s, ("r", 0, n), n, a // by); put(s, ("r", 2, n), n, a % by)
    elif word == "push": v = get(s, o[0], 8); s.r[4] = s.r[4] - 8 & M64; s.store(s.r[4], 8, v); s.did[-1] = ("push", s.r[4])  # it is no store of the program: whether the number matters shows where it is popped
    elif word == "pop": v = s.load(s.r[4], 8); s.r[4] = s.r[4] + 8 & M64; put(s, o[0], 8, v)
    else: raise Unknown(text)


def leads(text):
    """how an instruction ends the straight way: (word, place or None)"""
    m = re.match(r"(?:bnd )?(jmp|call|ret|j\w+|int3|ud2|hlt)\b ?(0x[0-9a-f]+)?", text)
    return (m[1], sign(int(m[2], 16), 8) if m[2] else None) if m else None


SEEDS = range(24)
FAR = 4000  # instructions on one way


def scratch(pairs):
    """only r10, r11 and the flags are different"""
    return all(a.r[:10] == b.r[:10] and a.r[12:] == b.r[12:] and a.memory() == b.memory() for a, b in pairs)


def clean(ways):
    """Whether no code behind a call, and none at the start of a function, uses r10, r11 or the flags before it writes them"""
    if ways.clean is None:
        ways.clean = True
        for root in ways.roots:
            pairs = []
            for seed in range(3):
                p = State(seed * 7919 + root); q = p.copy(); q.r[10] ^= 0x5555 << seed; q.r[11] ^= 0x3333 << 2 * seed; q.f = (1, 1, 9); pairs.append((p, q))
            no = later(ways.lines, pairs, root, set(), 20 * FAR, (), ways)
            if no: ways.clean = False; print("r10, r11 or the flags are used behind %x: %s" % (root, no)); break
    return ways.clean


def later(lines, pairs, at, seen, left, calls=(), ways=None):
    """None if the pairs of states are the same again on every way from here, else what was different"""
    while True:
        if all(a.same(b) for a, b in pairs): return None
        if at not in lines or left == 0: return "still different at %x" % at
        left -= 1
        raw, text = lines[at]; w = leads(text); behind = at + len(raw)
        if w:
            word, to = w
            if word == "jmp" and to in lines:
                if to < at:  # a loop: once is enough
                    if (to, calls) in seen: return None
                    seen.add((to, calls))
                at = to; continue
            if word == "call" and to in lines: calls += behind,; at = to; continue
            if word == "ret" and calls: calls, at = calls[:-1], calls[-1]; continue
            # a call into Rust: by the convention for calls it takes nothing from r10, r11 and the flags, and does not keep them
            if word == "call" and scratch(pairs): return None
            # the end of a function: whoever has called it
            if word == "ret" and scratch(pairs) and (ways.clean is True or clean(ways)): return None
            if word[0] == "j" and word != "jmp" and to in lines:
                if any(taken(a, word[1:]) != taken(b, word[1:]) for a, b in pairs): return "another way at %x: %s" % (at, text)
                if (to, calls) not in seen:
                    seen.add((to, calls)); no = later(lines, [(a.copy(), b.copy()) for a, b in pairs], to, seen, left, calls, ways)
                    if no: return no
                at = behind; continue
            return "still different at %x: %s: %s" % (at, text, ", ".join(sorted({NAMES[i] for a, b in pairs for i in range(16) if a.r[i] != b.r[i]} | {"flags" for a, b in pairs if a.f != b.f})))
        for a, b in pairs:
            a.did, b.did = [], []; step(a, text); step(b, text)
            if a.did != b.did: return "another access at %x: %s" % (at, text)
        at = behind


class Ways:
    """the way to an instruction: back to a place that the code can come to from anywhere, as long as there is one way only"""
    def __init__(s, lines, roots, blocks):
        s.lines, s.roots, s.into, s.kept, s.clean = lines, set(roots), collections.defaultdict(list), {}, None
        for a, (raw, text) in lines.items():
            w = leads(text)
            if w and w[1] in lines and w[0][0] == "j": s.into[w[1]].append((a, True))
            if not w or w[0] not in ("jmp", "ret", "int3", "ud2", "hlt"): s.into[a + len(raw)].append((a, False))
        s.first = {r[1] for r in blocks}
        # the words of the engine's state block, which is always there: reading another one of them is no fault
        s.words = {int(m[1], 16) for _, t in lines.values() for m in re.finditer(r"QWORD PTR \[rdi([+-]0x[0-9a-f]+)\]", t)}
    def back(s, a):
        """[(place, jumps)] up to a, without a"""
        way = []
        while len(way) < 3000:
            into = s.into[a]
            if a in s.roots: break
            if len(into) != 1:  # inside of a block the usual code goes straight on, and what comes back from the rare code brings the same registers
                straight = [x for x in into if not x[1]]
                if len(straight) != 1 or a in s.first: break
                into = straight
            a, jumps = into[0]
            if leads(s.lines[a][1]) and leads(s.lines[a][1])[0] == "call": break
            way.append((a, jumps))
        return way[::-1]
    def states(s, a):
        """states in front of the instruction at a, as they are if the code comes there on its way"""
        if a not in s.kept:
            way = s.back(a); good = []
            for seed in range(8000):
                if seed in (400, 2200):  # numbers of the right size are rare here, so they are made. Not before: a made one need not fit to the others
                    if len(good) >= 4: break
                    good = []
                t = State(seed * 1_000_003 + (way[0][0] if way else a)); ok = True; last = ""
                for x, jumps in way:
                    w = leads(s.lines[x][1])
                    if not w:
                        f = t.f; step(t, s.lines[x][1]); ok = not t.did or t.did[-1] != ("div", True)
                        if t.f != f: last = s.lines[x][1]
                    elif w[0] != "jmp": ok = taken(t, w[0][1:]) == jumps or seed >= 400 and bend(t, last, w[0][1:], jumps, seed < 2200)
                    if not ok: break
                if ok: good.append(t)
                if len(good) == len(SEEDS): break
            s.kept = {a: good}
        return s.kept[a]


def covers(ways, a, end, pairs):
    """The changed instruction gives a memory check its first address. True if the check still looks at all bytes that anybody touches who relies on it"""
    lines = ways.lines; x = end; span = None
    for want in ("rorx r10,r11", "and r10d,0x3fffff", "movsxd r10,", "sub r11,QWORD PTR [rdi+r10*1]", "add r11,|cmp r11,", "jb |cmp r11,|jae ", "cmp r11,|jae |mov r11,", "jae |mov r11,", "mov r11,"):
        if x not in lines or not lines[x][1].startswith(tuple(want.split("|"))): return False
        t = lines[x][1]; x += len(lines[x][0])
        if t.startswith("add r11,"): span = int(t.split(",")[1], 16) + 1
        if t.startswith("cmp r11,"): span = span or (1, 4, 8)[(int(re.search(r"\+(0x\w+)\]", t)[1], 16) - 16) // 8 % 3]
        if t == "mov r11,QWORD PTR [rdi+r10*1+0x8]": break
    else: return False
    first = [q.r[11] for p, q in pairs]
    todo = [(x, frozenset({"r11"}), [p.copy() for p, q in pairs])]; seen = set()
    while todo:
        x, have, states = todo.pop()
        while have and x in lines and (x, have) not in seen:
            seen.add((x, have)); raw, t = lines[x]; w = leads(t); x += len(raw)
            if w:
                if w[0] == "jmp" and w[1] in lines: x = w[1]
                elif w[0][0] == "j" and w[1] in lines: todo.append((w[1], have, [s.copy() for s in states]))
                elif w[0][0] != "j": break  # behind a call nothing is relied on
                continue
            m = re.search(r"(\w+) PTR \[r11([^\]]*)\]", t)
            if m and "r11" in have:
                o = operand("[" + (m[2].lstrip("+") or "0x0") + "]")
                for s, low in zip(states, first):
                    if not (at := address(s, o) - low & M64) < span or at + SIZES[m[1]] > span: return False
            for s in states: step(s, t)
            m = re.fullmatch(r"mov QWORD PTR \[(rdi[^\]*]+)\],(\w+)", t); g = re.fullmatch(r"mov r11,QWORD PTR \[(rdi[^\]*]+)\]", t)
            if m: have = have | {m[1]} if m[2] == "r11" and "r11" in have else have - {m[1]}
            elif g and g[1] in have: have = have | {"r11"}
            elif re.match(r"(?!cmp|test|push)\w+ r11", t): have = have - {"r11"}
    return True


def explain(ways, a, new, end):
    """The kind of a change. From a on the code is now the instructions `new`, and from `end` on it is the old one again"""
    lines = ways.lines; old = []; x = a
    while x < end: old.append(lines[x][1]); x += len(lines[x][0])
    if len(old) == len(new) == 1 and all(t[:4] == "jmp " and leads(t)[1] in ways.gives for t in old + new): return ("handover", "")
    if any(leads(t) for t in old + new): return ("same", "") if old == new else ("OPEN", "a jump: %s -> %s" % (old, new))
    try:
        for kind in ("same", "values"):
            states = [State(seed * 1_000_003 + a) for seed in SEEDS] if kind == "same" else ways.states(a)
            if len(states) < 4: states = [State(seed * 1_000_003 + a) for seed in SEEDS]  # none found that lead there: any numbers
            pairs = []
            for s in states:
                p, q = s.copy(), s.copy()
                for t in old: step(p, t)
                for t in new: step(q, t)
                for x in set(p.m) ^ set(q.m): (q if x in p.m else p).load(x, 1)  # what was only read is no difference
                pairs.append((p, q))
            alike = all(p.r == q.r and p.memory() == q.memory() for p, q in pairs)
            stores = lambda s, base: [x for x in s.did if x[0] == "store" and not (alike and x[2] == 8 and x[1] - base in ways.words)]  # it writes into the state block what is there already
            if any(stores(p, p.r[7]) != stores(q, q.r[7]) or ("div", True) in q.did and ("div", True) not in p.did for p, q in pairs):
                no = "another store or a fault"; continue
            if any({x for x in q.did if x[0] == "load"} - {x for x in p.did if x[0] == "load"} - {("load", s.r[7] + d, 8) for d in ways.words} for (p, q), s in zip(pairs, states)):
                no = "it reads elsewhere"; continue
            for p, q in pairs: p.did, q.did = [], []
            if kind == "same" and not alike: continue
            no = later(lines, [(p.copy(), q.copy()) for p, q in pairs], end, set(), FAR, (), ways)
            if no is None: return (kind if alike else "unused", "")
            if all(p.r[:11] == q.r[:11] and p.r[12:] == q.r[12:] for p, q in pairs) and covers(ways, a, end, pairs): return ("room", "")
        return ("OPEN", no)
    except Unknown as e: return ("OPEN", "not in the model: %s" % e)


def accepted(code, args):
    """the number of answers, and the accepted changes as lists of (place, bytes)"""
    answers = open(args[1], "rb").read()
    if b"accepted  byte " in answers:  # the output of --try, or a part of it
        found = re.findall(r"accepted  byte ([0-9a-f]+) from [0-9a-f]+ to ([0-9a-f]+)", answers.decode())
        return None, [[(int(a, 16), bytes([int(v, 16)]))] for a, v in found]
    zeros = [m.start() for m in re.finditer(b"\0", answers)]; asked = len(answers) - answers.count(255)
    if len(args) > 2:
        lines = open(args[2]).read().splitlines(); assert len(lines) == len(answers), "not the answers to these changes"
        return asked, [[(int(p.split(":")[0], 16), bytes.fromhex(p.split(":")[1])) for p in lines[i].split()] for i in zeros]
    assert len(answers) == 255 * len(code), "not the answers for this program"
    return asked, [[(i // 255, bytes([i % 255 + (i % 255 >= code[i // 255])]))] for i in zeros]


def main():
    args = [x for x in sys.argv[1:] if x[:2] != "--"]
    code, (shared, distance, gives), roots, blocks = program(args[0]); asked, changes = accepted(code, args)
    lines = {a: (x, t) for a, x, t in disassemble(code, 64)}; owner = {a + i: a for a, (x, _) in lines.items() for i in range(len(x))}
    ways = Ways(dict(lines), roots, blocks); ways.gives = {x - distance for x in gives}
    for a, x, t in disassemble(shared):  # the routines that all programs share lie `distance` in front of the code
        t = re.sub(r"^(call|jmp|j\w+) (0x[0-9a-f]+)$", lambda m: "%s %#x" % (m[1], int(m[2], 16) - distance & M64), t); ways.lines[a - distance] = x, t
    counts = collections.Counter(); places = collections.defaultdict(set); rest = []
    for pieces in changes:
        now = [(a + i, v) for a, new in pieces for i, v in enumerate(new) if code[a + i] != v]
        if all(a < 64 for a, _ in now): k = "filling"
        elif all(a >= 64 and lines[owner[a]][1].startswith("rorx r10,r11") and a - owner[a] == 5 for a, _ in now): k = "guess"
        else: rest.append(now); continue
        counts[k] += 1; places[k].add(now[0][0] if now else 0)
    slots = bytearray(); at = []
    for now in rest:  # each changed piece of code, from the first instruction that is touched, with enough behind it
        a = owner[min(now)[0]]; size = max(now)[0] - a + 48; s = bytearray(code[a:a + size].ljust(size, b"\x90"))
        for x, v in now: s[x - a] = v
        at.append(len(slots)); slots += s + b"\x90" * 16
    new = {a: (x, t) for a, x, t in disassemble(bytes(slots))} if rest else {}; shown = collections.OrderedDict()
    for now, start in zip(rest, at):
        low, high = min(now)[0], max(now)[0]; a = owner[low]; texts = []; x = 0
        while a + x <= high or a + x not in lines and a + x != len(code) and a + x < high + 24:
            raw, t = new[start + x]; w = leads(t)
            if w and w[1] is not None: t = re.sub(r"0x[0-9a-f]+$", lambda m: "%#x" % (int(m[0], 16) - start + a & M64), t)
            texts.append(t); x += len(raw)
        k, why = explain(ways, a, texts, a + x) if a + x in lines or a + x == len(code) else ("OPEN", "it does not meet the old code again")
        counts[k] += 1; places[k].add(low); shown.setdefault((k, a, lines[a][1], why), []).append(", ".join(texts))
    print("%s: %s accepted%s" % (os.path.basename(args[0]), len(changes), "" if asked is None else " of %d" % asked))
    for k in ("filling", "guess", "same", "values", "unused", "room", "handover", "OPEN"): print("%-8s %8d changes at %6d places" % (k, counts[k], len(places[k])))
    for (k, a, old, why), xs in shown.items():
        if k == "OPEN" or "--all" in sys.argv:
            print("%-7s %6x  %-38s %4d changes, %s%s" % (k, a, old, len(xs), "; ".join(sorted(set(xs))[:4]), "   | " + why if why else ""))
    return 1 if counts["OPEN"] else 0


if __name__ == "__main__": sys.exit(main())
