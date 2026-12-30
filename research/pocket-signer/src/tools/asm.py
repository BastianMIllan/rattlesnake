#!/usr/bin/env python3
"""asm.py - one-file assembler + linker + header fixer for the Game Boy (Color), RGBDS syntax.

  python3 asm.py main.asm [more.asm] -o out.gbc -s out.sym [-m out.map] [-I dir] [-D NAME=VALUE]
                 [-t TITLE] [--mbc 0x19] [--ram 0] [--fill 0xFF]

One pass over the source like rgbasm; what is not known yet becomes a patch that the link step fills in.
"""
import sys, os, re, math

class AsmError(Exception): pass
class Unresolved(Exception): pass

TYPES = {  # start, end(excl), first bank, last bank, has data
    'ROM0': (0x0000, 0x4000, 0, 0, True),   'ROMX': (0x4000, 0x8000, 1, 511, True),
    'VRAM': (0x8000, 0xA000, 0, 1, False),  'SRAM': (0xA000, 0xC000, 0, 15, False),
    'WRAM0': (0xC000, 0xD000, 0, 0, False), 'WRAMX': (0xD000, 0xE000, 1, 7, False),
    'OAM': (0xFE00, 0xFEA0, 0, 0, False),   'HRAM': (0xFF80, 0xFFFF, 0, 0, False)}

class Section:
    __slots__ = ('name', 'type', 'addr', 'bank', 'align', 'alignofs', 'data', 'size', 'rom', 'mod', 'where', 'cap')
    def __init__(s, name, typ, addr, bank, align, alignofs, mod, where):
        s.name, s.type, s.addr, s.bank, s.align, s.alignofs, s.mod, s.where = name, typ, addr, bank, align, alignofs, mod, where
        lo, hi, b0, b1, s.rom = TYPES[typ]
        if b0 == b1: s.bank = b0
        s.data = bytearray(); s.size = 0
        s.cap = (hi - addr) if addr is not None else hi - lo

class Rel:
    """address inside a section that has no fixed place yet"""
    __slots__ = ('s', 'o')
    def __init__(self, s, o): self.s, self.o = s, o
    def __add__(self, x):
        if type(x) is int: return Rel(self.s, self.o + x)
        raise Unresolved
    __radd__ = __add__
    def __sub__(self, x):
        if type(x) is int: return Rel(self.s, self.o - x)
        if type(x) is Rel and x.s is self.s: return self.o - x.o
        raise Unresolved
    def _cmp(self, x):
        if type(x) is Rel and x.s is self.s: return self.o - x.o
        raise Unresolved
    def __eq__(self, x): return self._cmp(x) == 0
    def __ne__(self, x): return self._cmp(x) != 0
    def __lt__(self, x): return self._cmp(x) < 0
    def __gt__(self, x): return self._cmp(x) > 0
    def __le__(self, x): return self._cmp(x) <= 0
    def __ge__(self, x): return self._cmp(x) >= 0
    __hash__ = None
    def _no(self, *a): raise Unresolved
    __mul__ = __rmul__ = __floordiv__ = __rfloordiv__ = __mod__ = __rmod__ = __and__ = __rand__ = _no
    __or__ = __ror__ = __xor__ = __rxor__ = __lshift__ = __rlshift__ = __rshift__ = __rrshift__ = _no
    __neg__ = __invert__ = __bool__ = __rsub__ = __pow__ = __rpow__ = __int__ = _no

class Sym:
    __slots__ = ('kind', 'val', 'sec')
    def __init__(s, kind, val, sec=None): s.kind, s.val, s.sec = kind, val, sec

def w32(x):
    if type(x) is int:
        if -0x80000000 <= x <= 0x7FFFFFFF: return x
        x &= 0xFFFFFFFF
        return x - (1 << 32) if x & 0x80000000 else x
    return x

TOK = re.compile(r'''\s*(?:
  (?P<str>"(?:[^"\\]|\\.)*") | (?P<chr>'(?:[^'\\]|\\.[^']*)') |
  (?P<fix>[0-9][0-9_]*\.[0-9]+(?:[qQ][0-9]+)?) |
  (?P<hex>\$[0-9A-Fa-f_]+|0[xX][0-9A-Fa-f_]+) | (?P<bin2>0[bB][01_]+) | (?P<oct2>0[oO][0-7_]+) | (?P<dec>[0-9][0-9_]*) |
  (?P<gfx>`[0-3]{1,8}) |
  (?P<id>\#?[A-Za-z_][A-Za-z0-9_$\#@]*(?:\.[A-Za-z0-9_$\#@]+)?|\.[A-Za-z_][A-Za-z0-9_$\#@]*|\.\.) |
  (?P<at>@) | (?P<anon>:[+]+|:[-]+) |
  (?P<op>\*\*|<<|>>>|>>|<=|>=|===|!==|==|!=|&&|\|\||\+\+|[-+*/%&|^~!<>(),\[\]])
)''', re.X)
BINPCT = re.compile(r'%([01_]+)'); OCTAMP = re.compile(r'&([0-7_]+)')
ESC = {'n': '\n', 'r': '\r', 't': '\t', '0': '\0', '\\': '\\', '"': '"', "'": "'", '{': '{', '}': '}', ',': ',', '(': '(', ')': ')'}
def unescape(s):
    if '\\' not in s: return s
    return re.sub(r'\\(.)', lambda m: ESC.get(m.group(1), m.group(1)), s)

FUNCS = {'HIGH', 'LOW', 'BANK', 'DEF', 'STRLEN', 'STRCAT', 'STRSUB', 'STRUPR', 'STRLWR', 'STRIN', 'STRFIND', 'STRCMP', 'STRFMT', 'SIZEOF',
         'STARTOF', 'ISCONST', 'MUL', 'DIV', 'SIN', 'COS', 'TAN', 'ASIN', 'ACOS', 'ATAN', 'ATAN2', 'ROUND', 'CEIL', 'FLOOR', 'FMOD', 'POW',
         'LOG', 'CHARLEN', 'STRCHAR', 'STRSLICE', 'BYTELEN', 'BITWIDTH', 'TZCOUNT', 'INCHARMAP', 'READFILE', 'REVCHAR', 'STRRPL'}

LEVELS = [('||',), ('&&',), ('==', '!=', '<', '>', '<=', '>=', '===', '!=='), ('+', '-', '++'), ('&', '|', '^'), ('<<', '>>', '>>>'), ('*', '/', '%')]
PREC = {op: i for i, l in enumerate(LEVELS) for op in l}

class Expr:
    __slots__ = ('f', 'names', 'text', 'const')
    def __init__(s, f, names, text, const): s.f, s.names, s.text, s.const = f, names, text, const

def tokenize(t):
    out = []; i = 0; n = len(t); prev_operand = False
    while True:
        while i < n and t[i] in ' \t': i += 1
        if i >= n: break
        if not prev_operand and t[i] in '%&':
            m = (BINPCT if t[i] == '%' else OCTAMP).match(t, i)
            if m:
                out.append(('num', int(m.group(1).replace('_', ''), 2 if t[i] == '%' else 8))); i = m.end(); prev_operand = True; continue
        m = TOK.match(t, i)
        if not m: raise AsmError('cannot read expression at: ' + t[i:i + 30])
        k = m.lastgroup; v = m.group(k); i = m.end()
        if k == 'str': out.append(('str', unescape(v[1:-1])))
        elif k == 'chr': out.append(('chr', unescape(v[1:-1])))
        elif k == 'hex': out.append(('num', int(v.replace('$', '').replace('_', ''), 16)))
        elif k == 'dec': out.append(('num', int(v.replace('_', ''))))
        elif k == 'bin2': out.append(('num', int(v[2:].replace('_', ''), 2)))
        elif k == 'oct2': out.append(('num', int(v[2:].replace('_', ''), 8)))
        elif k == 'fix':
            q = 16; vv = v.lower()
            if 'q' in vv: vv, qq = vv.split('q'); q = int(qq)
            out.append(('num', int(round(float(vv.replace('_', '')) * (1 << q)))))
        elif k == 'gfx':
            hi = lo = 0
            for c in v[1:]: c = int(c); lo = lo << 1 | (c & 1); hi = hi << 1 | (c >> 1)
            out.append(('num', hi << 8 | lo))
        elif k in ('at', 'anon'): out.append((k, v))
        elif k == 'id': out.append(('id', v))
        else: out.append(('op', v))
        prev_operand = not (k == 'op' and v not in (')', ']'))
    return out

class Asm:
    def __init__(self):
        self.syms = {}; self.sections = []; self.byname = {}
        self.sec = None; self.lsec = None; self.scope = ''
        self.patches = []; self.ecache = {}; self.icache = {}; self.lcache = {}
        self.incdirs = ['.']; self.linking = False
        self.hasequs = False; self.uniq = 0; self.secstack = []
        self.charmaps = {'main': {}}; self.cmap = self.charmaps['main']; self.cmapstack = []
        self.anon = []; self.rs = 0; self.blocks = {}; self.keep = []
        self.cur = None; self.pscope = ''; self.ppc = None; self.psnap = None; self.panon = 0
        self.args = None; self.trace = []; self.warned = 0; self.asserts = []; self.files = []
        self.depth = 0
        self.unionofs = []; self.back = 0

    # ---------- expressions
    def warn(self, msg):
        self.warned += 1
        if self.warned <= 40: sys.stderr.write('warning: %s: %s\n' % (self.place(), msg))
    def place(self):
        return self.cur and '%s:%d' % self.cur or '?'
    def num(self, v):
        if type(v) is str:
            b = self.mapstr(v)
            if len(b) > 4: raise AsmError('string %r used as a number' % v)
            if not b: raise AsmError('empty string used as a number')
            return int.from_bytes(bytes(x & 255 for x in b), 'big') if len(b) > 1 else b[0]
        return v
    def mapstr(self, s):
        cm = self.cmap
        if not cm: return list(s.encode('utf-8'))
        out = []; i = 0; mx = max(map(len, cm))
        while i < len(s):
            for l in range(min(mx, len(s) - i), 0, -1):
                v = cm.get(s[i:i + l])
                if v is not None: out.extend(v); i += l; break
            else: out.extend(s[i].encode('utf-8')); i += 1
        return out

    def sym(self, name):
        full = name
        if name[0] == '#': full = name = name[1:]
        if name[0] == '.': full = (self.pscope if self.linking else self.scope) + name
        if self.psnap is not None and full in self.psnap: return self.psnap[full]
        s = self.syms.get(full)
        if s is None:
            if name == '_NARG':
                if self.args is None: raise AsmError('_NARG outside of a macro')
                return len(self.args)
            if name == '_RS': return self.rs
            if self.linking: raise AsmError('undefined symbol ' + full)
            raise Unresolved(full)
        if s.kind == 'label':
            sec = s.sec
            if sec.addr is not None: return sec.addr + s.val
            return Rel(sec, s.val)
        if s.kind == 'macro': raise AsmError(full + ' is a macro')
        return s.val

    def expr(self, text):
        e = self.ecache.get(text)
        if e is None:
            toks = tokenize(text)
            self.toks, self.tp, self.names = toks, 0, []
            if not toks: raise AsmError('empty expression')
            f = self.p_bin(0)
            if self.tp != len(toks): raise AsmError('unexpected %r in expression %r' % (toks[self.tp][1], text))
            const = None
            if len(toks) == 1 and toks[0][0] == 'num': const = toks[0][1]
            e = Expr(f, self.names, text, const); self.ecache[text] = e
        return e
    def peek(self):
        return self.toks[self.tp] if self.tp < len(self.toks) else (None, None)
    def want(self, op):
        k, v = self.peek()
        if k != 'op' or v != op: raise AsmError('expected %r, found %r' % (op, v))
        self.tp += 1
    def p_bin(self, lvl):
        if lvl == len(LEVELS): return self.p_un()
        a = self.p_bin(lvl + 1)
        while True:
            k, v = self.peek()
            if k != 'op' or v not in LEVELS[lvl]: return a
            self.tp += 1; a = self.mkbin(v, a, self.p_bin(lvl + 1))
    def mkbin(self, op, a, b):
        N = self.num
        def dv(x, y):
            if type(y) is int and y == 0: raise AsmError('division by zero')
            return x // y
        def md(x, y):
            if type(y) is int and y == 0: raise AsmError('division by zero')
            return x % y
        def plus(x, y): return w32(x + y)
        if op == '++' or op == '===' or op == '!==':
            return {'++': lambda: str(a()) + str(b()), '===': lambda: int(a() == b()), '!==': lambda: int(a() != b())}[op]
        t = {'+': plus, '-': lambda x, y: w32(x - y), '*': lambda x, y: w32(x * y), '/': dv, '%': md,
             '<<': lambda x, y: w32(x << y) if y >= 0 else x >> -y, '>>': lambda x, y: x >> y, '>>>': lambda x, y: (x & 0xFFFFFFFF) >> y,
             '&': lambda x, y: x & y, '|': lambda x, y: x | y, '^': lambda x, y: x ^ y,
             '==': lambda x, y: int(x == y), '!=': lambda x, y: int(x != y), '<': lambda x, y: int(x < y), '>': lambda x, y: int(x > y),
             '<=': lambda x, y: int(x <= y), '>=': lambda x, y: int(x >= y)}
        if op == '&&': return lambda: int(bool(N(a())) and bool(N(b())))
        if op == '||': return lambda: int(bool(N(a())) or bool(N(b())))
        g = t[op]
        def f():
            x, y = a(), b()
            if type(x) is str: x = N(x)
            if type(y) is str: y = N(y)
            return g(x, y)
        return f
    def p_un(self):
        k, v = self.peek(); N = self.num
        if k == 'op' and v in '-+~!':
            self.tp += 1; a = self.p_un()
            if v == '-': return lambda: w32(-N(a()))
            if v == '+': return lambda: N(a())
            if v == '~': return lambda: ~N(a())
            return lambda: int(not N(a()))
        a = self.p_atom()
        k, v = self.peek()
        if k == 'op' and v == '**':
            self.tp += 1; b = self.p_un()
            return lambda: w32(N(a()) ** N(b()))
        return a
    def p_atom(self):
        k, v = self.peek(); self.tp += 1
        if k == 'num':
            v = w32(v) ; return lambda: v
        if k == 'str': return lambda: v
        if k == 'chr':
            return lambda: self.num(v)
        if k == 'at': return self.getpc
        if k == 'anon':
            n = len(v) - 1
            fwd = v[1] == '+'
            def g():
                base = self.panon if self.linking else len(self.anon)
                i = base + n - 1 if fwd else base - n
                if i < 0: raise AsmError('no anonymous label before this')
                if i >= len(self.anon):
                    if self.linking: raise AsmError('no anonymous label after this')
                    raise Unresolved
                sec, o = self.anon[i]
                return sec.addr + o if sec.addr is not None else Rel(sec, o)
            return g
        if k == 'op' and v == '(':
            a = self.p_bin(0); self.want(')'); return a
        if k == 'id':
            nk, nv = self.peek()
            if nk == 'op' and nv == '(' and v.upper() in FUNCS: return self.p_func(v.upper())
            self.names.append(v)
            return lambda: self.sym(v)
        raise AsmError('unexpected %r in expression' % (v if v is not None else 'end',))
    def getpc(self):
        if self.linking: sec, o = self.ppc
        else:
            sec = self.lsec or self.sec
            if sec is None: raise AsmError('@ outside of a section')
            o = sec.size - self.back # @ = start of the statement, as in rgbasm
        return sec.addr + o if sec.addr is not None else Rel(sec, o)
    def p_func(self, fn):
        self.want('('); N = self.num
        if fn in ('DEF', 'BANK', 'SIZEOF', 'STARTOF'):
            k, v = self.peek(); self.tp += 1; self.want(')')
            if fn == 'DEF':
                def d():
                    n = v if v[0] != '.' else self.scope + v
                    return int(n in self.syms or n == '_NARG' and self.args is not None)
                return d
            def secof():
                if k == 'at': return self.ppc[0] if self.linking else (self.lsec or self.sec)
                if k == 'str':
                    s = self.byname.get(v)
                    if s is None:
                        if self.linking: raise AsmError('no section named ' + v)
                        raise Unresolved
                    return s
                n = v if v[0] != '.' else (self.pscope if self.linking else self.scope) + v
                s = self.syms.get(n)
                if s is None:
                    if self.linking: raise AsmError('undefined symbol ' + n)
                    raise Unresolved
                if s.kind != 'label': raise AsmError('%s(%s): not a label' % (fn, n))
                return s.sec
            if fn == 'BANK':
                def g():
                    s = secof()
                    if s.bank is None: raise Unresolved
                    return s.bank
                return g
            if fn == 'STARTOF':
                def g():
                    s = secof()
                    return s.addr if s.addr is not None else Rel(s, 0)
                return g
            def g():
                if not self.linking: raise Unresolved
                return secof().size
            return g
        args = []
        if self.peek() != ('op', ')'):
            args.append(self.p_bin(0))
            while self.peek() == ('op', ','): self.tp += 1; args.append(self.p_bin(0))
        self.want(')')
        a = args; Q = 65536.0
        fx = lambda x: int(round(x * Q))
        T = {
            'HIGH': lambda: N(a[0]()) >> 8 & 255, 'LOW': lambda: N(a[0]()) & 255,
            'STRLEN': lambda: len(a[0]()), 'BYTELEN': lambda: len(a[0]().encode()), 'CHARLEN': lambda: len(self.mapstr(a[0]())),
            'STRCAT': lambda: ''.join(str(x()) for x in a), 'STRUPR': lambda: a[0]().upper(), 'STRLWR': lambda: a[0]().lower(),
            'STRSUB': lambda: (lambda s, p, l: s[p - 1 if p > 0 else len(s) + p:][:l])(a[0](), N(a[1]()), N(a[2]()) if len(a) > 2 else 1 << 30),
            'STRSLICE': lambda: a[0]()[N(a[1]()):(N(a[2]()) if len(a) > 2 else None)],
            'STRIN': lambda: a[0]().find(a[1]()) + 1, 'STRFIND': lambda: a[0]().find(a[1]()),
            'STRRPL': lambda: a[0]().replace(a[1](), a[2]()),
            'STRCMP': lambda: (lambda x, y: (x > y) - (x < y))(a[0](), a[1]()),
            'STRFMT': lambda: self.strfmt(a[0](), [x() for x in a[1:]]),
            'STRCHAR': lambda: a[0]()[N(a[1]())], 'INCHARMAP': lambda: int(a[0]() in self.cmap),
            'READFILE': lambda: open(self.find(a[0]()), encoding='utf-8').read(),
            'MUL': lambda: w32(N(a[0]()) * N(a[1]()) >> 16), 'DIV': lambda: w32((N(a[0]()) << 16) // N(a[1]())),
            'SIN': lambda: fx(math.sin(N(a[0]()) / Q * 2 * math.pi)), 'COS': lambda: fx(math.cos(N(a[0]()) / Q * 2 * math.pi)),
            'TAN': lambda: fx(math.tan(N(a[0]()) / Q * 2 * math.pi)), 'ASIN': lambda: fx(math.asin(N(a[0]()) / Q) / 2 / math.pi),
            'ACOS': lambda: fx(math.acos(N(a[0]()) / Q) / 2 / math.pi), 'ATAN': lambda: fx(math.atan(N(a[0]()) / Q) / 2 / math.pi),
            'ATAN2': lambda: fx(math.atan2(N(a[0]()), N(a[1]())) / 2 / math.pi),
            'ROUND': lambda: (N(a[0]()) + 32768) >> 16 << 16, 'CEIL': lambda: -(-N(a[0]()) >> 16) << 16, 'FLOOR': lambda: N(a[0]()) >> 16 << 16,
            'FMOD': lambda: N(a[0]()) % N(a[1]()), 'POW': lambda: fx((N(a[0]()) / Q) ** (N(a[1]()) / Q)),
            'LOG': lambda: fx(math.log(N(a[0]()) / Q, N(a[1]()) / Q)),
            'BITWIDTH': lambda: (N(a[0]()) & 0xFFFFFFFF).bit_length(),
            'TZCOUNT': lambda: (lambda x: 32 if x == 0 else (x & -x).bit_length() - 1)(N(a[0]()) & 0xFFFFFFFF),
        }
        if fn == 'ISCONST':
            def g():
                try: return int(type(a[0]()) is not Rel)
                except Unresolved: return 0
            return g
        if fn not in T: raise AsmError(fn + ' is not supported')
        return T[fn]

    def const(self, text):
        try: v = self.expr(text).f()
        except Unresolved as e: raise AsmError('%s: not known at this point (%s)' % (text, e))
        v = self.num(v)
        if type(v) is Rel: raise AsmError(text + ': address is not fixed yet, a constant is needed here')
        return v
    def string(self, text):
        v = self.expr(text).f()
        if type(v) is not str: raise AsmError('a string is needed: ' + text)
        return v
    def strfmt(self, f, vals):
        vals = list(vals)
        def r(m):
            if m.group(0) == '%%': return '%'
            return self.fmtval(m.group(1), vals.pop(0))
        return re.sub(r'%(?:%|([+ ]?#?-?0?\d*(?:\.\d+)?[duxXbofs]))', r, f)
    def fmtval(self, spec, v):
        m = re.fullmatch(r'([+ ]?)(#?)(-?)(0?)(\d*)(?:\.(\d+))?(?:q\d+)?([duxXbofs]?)', spec or '')
        if not m: raise AsmError('bad format ' + spec)
        sign, ex, left, zero, width, frac, t = m.groups()
        if type(v) is str: s = v
        else:
            v = self.num(v)
            if type(v) is Rel: raise AsmError('address not fixed yet')
            if not t: t = 'X'; ex = '#' if not spec else ex
            u = v & 0xFFFFFFFF
            if t == 'd': s = str(abs(v)); sg = '-' if v < 0 else sign
            elif t == 'f': s = '%.*f' % (int(frac) if frac else 5, abs(v) / 65536.0); sg = '-' if v < 0 else sign
            else:
                s = {'u': '%d' % u, 'x': '%x' % u, 'X': '%X' % u, 'o': '%o' % u, 'b': bin(u)[2:]}.get(t)
                if s is None: raise AsmError('format %r wants a string' % spec)
                sg = sign + ({'x': '$', 'X': '$', 'b': '%', 'o': '&'}.get(t, '') if ex else '')
            if zero and width: s = s.zfill(int(width) - len(sg))
            s = sg + s
        if width: s = s.ljust(int(width)) if left else s.rjust(int(width))
        return s

    # ---------- output
    def pc(self): return self.lsec or self.sec
    def need_sec(self, data=True):
        if self.sec is None: raise AsmError('code or data outside of a SECTION')
        if data and not self.sec.rom: raise AsmError('data in RAM section "%s"' % self.sec.name)
    def emit(self, b):
        s = self.sec
        if s is None or not s.rom: self.need_sec()
        s.data += b; s.size += len(b)
        if s.size > s.cap: raise AsmError('section "%s" is too big: %d bytes, place for %d' % (s.name, s.size, s.cap))
        if self.lsec: self.lsec.size += len(b)
    def skip(self, n):
        if self.sec is None: raise AsmError('DS outside of a SECTION')
        if n < 0: raise AsmError('DS with a negative size %d' % n)
        if self.sec.rom: self.emit(bytes([self.fill]) * n)
        else:
            self.sec.size += n
            if self.sec.size > self.sec.cap: raise AsmError('section "%s" is too big: %d bytes, place for %d' % (self.sec.name, self.sec.size, self.sec.cap))
    def patch(self, kind, e, nbytes, back=0):
        """value not known yet: remember where. back = bytes from operand to start of the instruction"""
        snap = None
        for n in e.names:
            full = self.scope + n if n[0] == '.' else n
            s = self.syms.get(full)
            if s is not None and s.kind in ('equ', 'var', 'equs'): snap = snap or {}; snap[full] = s.val
            elif s is None and n == '_NARG': snap = snap or {}; snap[n] = len(self.args)
        p = self.pc()
        self.patches.append((kind, e, self.sec, self.sec.size, p, p.size - back, self.scope, snap, self.cur, len(self.anon), self.cmap))
        self.emit(bytes(nbytes))
    def store(self, kind, v, pcsec_ofs):
        """value -> bytes"""
        if kind == 'b':
            if not -128 <= v <= 255: self.warn('value %d ($%X) does not fit in 8 bits' % (v, v & 0xFFFFFFFF))
            return bytes((v & 255,))
        if kind == 'w':
            if not -32768 <= v <= 65535: self.warn('value %d ($%X) does not fit in 16 bits' % (v, v & 0xFFFFFFFF))
            return (v & 0xFFFF).to_bytes(2, 'little')
        if kind == 'l': return (v & 0xFFFFFFFF).to_bytes(4, 'little')
        if kind == 'h':
            if 0xFF00 <= v <= 0xFFFF: return bytes((v & 255,))
            if 0 <= v <= 255: return bytes((v,))
            raise AsmError('LDH needs an address in $FF00-$FFFF, not $%X' % v)
        if kind == 's':
            if not -128 <= v <= 127: raise AsmError('signed offset %d is not in -128..127' % v)
            return bytes((v & 255,))
        if kind == 'j':
            d = v - pcsec_ofs
            if type(d) is not int: raise Unresolved
            if not -128 <= d <= 127: raise AsmError('JR too far: %d bytes' % d)
            return bytes((d & 255,))
        raise AsmError(kind)
    def value(self, kind, e, n, back=0):
        c = e.const
        if c is not None and kind != 'j':
            self.emit(self.store(kind, c, None)); return
        self.back = back
        try:
            v = e.f()
            if type(v) is str: v = self.num(v)
            if kind == 'j':
                p = self.pc(); o = p.size - back + 2
                b = self.store('j', v, p.addr + o if p.addr is not None else Rel(p, o))
            elif type(v) is Rel: raise Unresolved
            else: b = self.store(kind, v, None)
        except Unresolved:
            self.patch(kind, e, n, back); return
        finally: self.back = 0
        self.emit(b)

    # ---------- instructions
    R8 = {'b': 0, 'c': 1, 'd': 2, 'e': 3, 'h': 4, 'l': 5, '[hl]': 6, 'a': 7}
    R16 = {'bc': 0, 'de': 1, 'hl': 2, 'sp': 3}
    RP = {'bc': 0, 'de': 1, 'hl': 2, 'af': 3}
    CC = {'nz': 0, 'z': 1, 'nc': 2, 'c': 3}
    ALU = {'add': 0, 'adc': 1, 'sub': 2, 'sbc': 3, 'and': 4, 'xor': 5, 'or': 6, 'cp': 7}
    ROT = {'rlc': 0, 'rrc': 1, 'rl': 2, 'rr': 3, 'sla': 4, 'sra': 5, 'swap': 6, 'srl': 7}
    ONE = {'nop': b'\0', 'rlca': b'\7', 'rrca': b'\x0f', 'rla': b'\x17', 'rra': b'\x1f', 'daa': b'\x27', 'cpl': b'\x2f', 'scf': b'\x37', 'ccf': b'\x3f',
           'halt': b'\x76', 'di': b'\xf3', 'ei': b'\xfb', 'reti': b'\xd9', 'stop': b'\x10\x00'}
    MNEM = set(ONE) | set(ALU) | set(ROT) | {'ld', 'ldh', 'ldio', 'inc', 'dec', 'push', 'pop', 'jr', 'jp', 'call', 'ret', 'rst', 'bit', 'res', 'set'}

    def encode(self, m, raw):
        """-> (prefix bytes, operand kind or None, Expr or None)"""
        a = [re.sub(r'\s+', ' ', x.strip()) for x in raw]
        l = [re.sub(r'\s*([\[\]+-])\s*', r'\1', x.lower()) for x in a]
        n = len(a); R8, R16 = self.R8, self.R16
        def bad(): raise AsmError('no such instruction: %s %s' % (m, ', '.join(a)))
        def ex(t):
            if t.lower() in R8 or t.lower() in R16 or t.lower() == 'af' or t.startswith('['): bad()
            return self.expr(t)
        def mem(t): return t[1:-1].strip()
        if m in self.ONE:
            if n == 1 and l[0] == 'a' and m == 'cpl': n = 0
            if n == 1 and m == 'stop': return b'\x10', 'b', ex(a[0])
            if n: bad()
            return self.ONE[m], None, None
        if m in self.ALU:
            k = self.ALU[m]
            if m == 'add' and n == 2 and l[0] == 'hl':
                if l[1] not in R16: bad()
                return bytes((0x09 | R16[l[1]] << 4,)), None, None
            if m == 'add' and n == 2 and l[0] == 'sp': return b'\xe8', 's', ex(a[1])
            if n == 2:
                if l[0] != 'a': bad()
                a, l = a[1:], l[1:]
            elif n != 1: bad()
            if l[0] in R8: return bytes((0x80 | k << 3 | R8[l[0]],)), None, None
            return bytes((0xC6 | k << 3,)), 'b', ex(a[0])
        if m in self.ROT:
            if n == 2 and l[0] == 'a': l = l[1:]; n = 1
            if n != 1 or l[0] not in R8: bad()
            return bytes((0xCB, self.ROT[m] << 3 | R8[l[0]])), None, None
        if m in ('bit', 'res', 'set'):
            if n != 2 or l[1] not in R8: bad()
            return bytes((0xCB, {'bit': 0x40, 'res': 0x80, 'set': 0xC0}[m] | R8[l[1]])), 'bit', ex(a[0])
        if m in ('inc', 'dec'):
            if n != 1: bad()
            if l[0] in R8: return bytes(((4 if m == 'inc' else 5) | R8[l[0]] << 3,)), None, None
            if l[0] in R16: return bytes(((3 if m == 'inc' else 0xB) | R16[l[0]] << 4,)), None, None
            bad()
        if m in ('push', 'pop'):
            if n != 1 or l[0] not in self.RP: bad()
            return bytes(((0xC5 if m == 'push' else 0xC1) | self.RP[l[0]] << 4,)), None, None
        if m == 'ret':
            if n == 0: return b'\xc9', None, None
            if n == 1 and l[0] in self.CC: return bytes((0xC0 | self.CC[l[0]] << 3,)), None, None
            bad()
        if m == 'rst':
            if n != 1: bad()
            return b'\xc7', 'rst', ex(a[0])
        if m in ('jr', 'jp', 'call'):
            if m == 'jp' and n == 1 and l[0] == 'hl': return b'\xe9', None, None
            c, cc, k = {'jr': (0x18, 0x20, 'j'), 'jp': (0xC3, 0xC2, 'w'), 'call': (0xCD, 0xC4, 'w')}[m]
            if n == 1: return bytes((c,)), k, ex(a[0])
            if n == 2 and l[0] in self.CC: return bytes((cc | self.CC[l[0]] << 3,)), k, ex(a[1])
            bad()
        if m in ('ldh', 'ldio'):
            if n != 2: bad()
            for x, y, d, cc in ((0, 1, 0xE0, 0xE2), (1, 0, 0xF0, 0xF2)):
                if l[y] == 'a' and l[x].startswith('['):
                    if l[x] in ('[c]', '[$ff00+c]'): return bytes((cc,)), None, None
                    return bytes((d,)), 'h', ex(mem(a[x]))
            bad()
        if m == 'ld':
            if n != 2: bad()
            d, s = l
            if d in R8 and s in R8:
                if d == '[hl]' and s == '[hl]': bad()
                return bytes((0x40 | R8[d] << 3 | R8[s],)), None, None
            IND = {'[bc]': 0x02, '[de]': 0x12, '[hl+]': 0x22, '[hli]': 0x22, '[hl-]': 0x32, '[hld]': 0x32}
            CI = ('[c]', '[$ff00+c]', '[0xff00+c]')
            if s == 'a' and d in IND: return bytes((IND[d],)), None, None
            if d == 'a' and s in IND: return bytes((IND[s] | 8,)), None, None
            if s == 'a' and d in CI: return b'\xe2', None, None
            if d == 'a' and s in CI: return b'\xf2', None, None
            if d in R8 and not s.startswith('[') and s not in R16: return bytes((0x06 | R8[d] << 3,)), 'b', ex(a[1])
            if d == 'sp' and s == 'hl': return b'\xf9', None, None
            if d == 'hl' and re.match(r'sp($|[+-])', s):
                r = a[1][2:].strip()
                return b'\xf8', 's', self.expr(r if r else '0')
            if d in R16 and not s.startswith('['): return bytes((0x01 | R16[d] << 4,)), 'w', ex(a[1])
            if d.startswith('[') and s == 'sp': return b'\x08', 'w', ex(mem(a[0]))
            if d.startswith('[') and s == 'a': return b'\xea', 'w', ex(mem(a[0]))
            if d == 'a' and s.startswith('['): return b'\xfa', 'w', ex(mem(a[1]))
        bad()

    def instr(self, t):
        """t = cached (prefix, kind, expr)"""
        pre, k, e = t
        if k is None: self.emit(pre); return
        if k == 'bit' or k == 'rst':
            v = self.num(e.f())
            if k == 'bit':
                if not 0 <= v <= 7: raise AsmError('bit number %d' % v)
                self.emit(bytes((0xCB, pre[1] | v << 3)))
            else:
                if v & ~0x38: raise AsmError('RST address $%X' % v)
                self.emit(bytes((0xC7 | v,)))
            return
        self.emit(pre)
        self.value(k, e, 2 if k == 'w' else 1, len(pre))

    # ---------- lines
    LABEL = re.compile(r'\s*((?:[A-Za-z_][\w$#@]*)?\.[\w$#@]+|[A-Za-z_][\w$#@]*)(::?)')
    LOCAL = re.compile(r'\s*(\.[A-Za-z_][\w$#@]*)(?=\s|$)')
    WORD = re.compile(r'\s*(#?[A-Za-z_][\w$#@]*(?:\.[\w$#@]+)?)')
    IDENT = re.compile(r'"(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)+\'|(?<![\w$#@.`])[A-Za-z_][\w$#@]*')
    @staticmethod
    def strip(t):
        if ';' not in t and '\\' not in t: return t.rstrip()
        i = 0; n = len(t); q = None
        while i < n:
            c = t[i]
            if c == '\\' : i += 2; continue
            if q:
                if c == q: q = None
            elif c == '"': q = c
            elif c == "'" and i + 2 < n and (t[i + 2] == "'" or t[i + 1] == '\\'):
                j = t.find("'", i + (3 if t[i + 1] == '\\' else 2)); i = j if j > 0 else i
            elif c == ';': return t[:i].rstrip()
            i += 1
        return t.rstrip()
    @staticmethod
    def split(t):
        """split at commas outside of strings and brackets"""
        t = t.strip()
        if not t: return []
        if '"' not in t and "'" not in t and '(' not in t and '[' not in t: return t.split(',') if ',' in t else [t]
        out = []; d = 0; q = None; st = 0; i = 0; n = len(t)
        while i < n:
            c = t[i]
            if c == '\\': i += 2; continue
            if q:
                if c == q: q = None
            elif c == '"': q = c
            elif c == "'" and i + 2 < n and (t[i + 2] == "'" or t[i + 1] == '\\'):
                j = t.find("'", i + (3 if t[i + 1] == '\\' else 2)); i = j if j > 0 else i
            elif c in '([': d += 1
            elif c in ')]': d -= 1
            elif c == ',' and d == 0: out.append(t[st:i]); st = i + 1
            i += 1
        out.append(t[st:])
        if not out[-1].strip(): out.pop()
        return out

    def load(self, path):
        with open(path, encoding='utf-8', errors='surrogateescape') as f: s = f.read()
        s = s.replace('\r\n', '\n')
        if '/*' in s:
            def blank(m):
                g = m.group(0)
                return '\n' * g.count('\n') if g.startswith('/*') else g
            s = re.sub(r'"(?:[^"\\\n]|\\.)*"|;[^\n]*|/\*.*?\*/', blank, s, flags=re.S)
        out = []; pend = None
        for i, l in enumerate(s.split('\n'), 1):
            if pend is not None: l = pend[0] + ' ' + l.lstrip(); ln = pend[1]; pend = None
            else: ln = i
            if '\\' in l:
                r = self.strip(l)
                if r.endswith('\\') and not r.endswith('\\\\'): pend = (r[:-1], ln); continue
            out.append((l, path, ln))
        return out
    def find(self, name):
        cands = [name] + [os.path.join(d, name) for d in self.incdirs]
        if self.cur: cands.append(os.path.join(os.path.dirname(self.cur[0]), name))
        for c in cands:
            if os.path.isfile(c): self.files.append(c); return c
        raise AsmError('file not found: ' + name)

    def word(self, t):
        """first word after an optional label, for block scanning"""
        r = self.lcache.get(t)
        if r is None:
            s = self.strip(t); m = self.LABEL.match(s)
            if m and s[m.end():].strip()[:1] != ':': s2 = s[m.end():]
            else: s2 = s
            w = self.WORD.match(s2); r = w.group(1).upper() if w else ''
            self.lcache[t] = r
        return r
    def block_end(self, lines, i, opener, closer):
        """index of the line that closes the block opened just before i"""
        k = (id(lines), i, closer); r = self.blocks.get(k)
        if r is not None: return r
        d = 1; j = i
        while j < len(lines):
            w = self.word(lines[j][0])
            if w in opener: d += 1
            elif w == closer:
                d -= 1
                if d == 0: self.blocks[k] = j; self.keep.append(lines); return j
            j += 1
        raise AsmError('%s without %s' % ('/'.join(opener), closer))
    def if_skip(self, lines, i):
        """from i on find the next ELIF/ELSE/ENDC of this level"""
        k = (id(lines), i, 'IF'); r = self.blocks.get(k)
        if r is not None: return r
        d = 0; j = i
        while j < len(lines):
            w = self.word(lines[j][0])
            if w == 'IF': d += 1
            elif w == 'ENDC':
                if d == 0: break
                d -= 1
            elif d == 0 and w in ('ELIF', 'ELSE'): break
            j += 1
        else: raise AsmError('IF without ENDC')
        self.blocks[k] = j; self.keep.append(lines); return j

    def expand(self, t):
        if '\\' in t and self.args is not None: t = self.macargs(t)
        elif '\\@' in t: t = t.replace('\\@', '_u%d' % self.uniq)
        if '{' in t: t = self.interp(t)
        return t
    def macargs(self, t):
        a = self.args
        def r(m):
            g = m.group(0)
            if g == '\\\\': return g
            if g == '\\@': return self.uname
            if g == '\\#': return ', '.join(a)
            if g[1] == '<':
                x = g[2:-1]
                n = int(x) if x.lstrip('-').isdigit() else self.const(x)
                if n < 0: n += len(a) + 1
            else: n = int(g[1])
            if n < 1 or n > len(a): raise AsmError('macro argument \\%d is missing' % n)
            return a[n - 1]
        return re.sub(r'\\(?:[1-9@#\\]|<[^>]*>)', r, t)
    def interp(self, t):
        for _ in range(64):
            m = re.search(r'(?<!\\)\{([^{}]*)\}', t)
            if not m: return t
            b = m.group(1); spec = ''
            if ':' in b: spec, b = b.split(':', 1)
            t = t[:m.start()] + self.fmtval(spec, self.expr(b.strip()).f()) + t[m.end():]
        raise AsmError('too deep interpolation')
    def equs(self, t):
        for _ in range(64):
            hit = False
            def r(m):
                nonlocal hit
                g = m.group(0)
                s = self.syms.get(g)
                if s is None or s.kind != 'equs': return g
                b = t[:m.start()].rstrip()
                if re.search(r'(?:^|\s)(?:DEF|REDEF|PURGE|MACRO)$|DEF\s*\($|#$', b, re.I): return g
                hit = True; return s.val
            t2 = self.IDENT.sub(r, t)
            if not hit: return t
            t = t2
        raise AsmError('endless EQUS expansion')

    def run(self, lines):
        """returns 'BREAK' when a BREAK was met"""
        i = 0; n = len(lines); ifs = 0
        self.depth += 1
        if self.depth > 200: raise AsmError('macros or includes nested too deep')
        icache = self.icache
        while i < n:
            raw, fn, ln = lines[i]; i += 1
            c = icache.get(raw)
            if c is not None: # plain instruction without a label, seen before
                self.cur = (fn, ln); self.instr(c); continue
            if not raw or raw.isspace(): continue
            self.cur = (fn, ln)
            w = self.word(raw)
            if w == 'MACRO':
                t = self.strip(raw); m = re.match(r'\s*MACRO\s+(\w+)', t, re.I) or re.match(r'\s*(\w+)::?\s*MACRO', t, re.I)
                if not m: raise AsmError('MACRO without a name')
                j = self.block_end(lines, i, (), 'ENDM')
                self.syms[m.group(1)] = Sym('macro', lines[i:j]); i = j + 1; continue
            t = self.strip(raw)
            if not t: continue
            t0 = t
            if '\\' in t or '{' in t: t = self.expand(t)
            if self.hasequs: t = self.equs(t)
            if '\n' in t:
                if self.run([(x, fn, ln) for x in t.split('\n')]): self.depth -= 1; return 'BREAK'
                continue
            # label
            if t is not t0: w = None
            s = t
            m = self.LABEL.match(s)
            if m: self.label(m.group(1)); s = s[m.end():]
            else:
                m = self.LOCAL.match(s)
                if m: self.label(m.group(1)); s = s[m.end():]
                else:
                    st = s.lstrip()
                    if st[:1] == ':' and st[1:2] not in ('+', '-', ':'):
                        p = self.pc()
                        if p is None: raise AsmError('label outside of a section')
                        self.anon.append((p, p.size)); s = st[1:]
            m = self.WORD.match(s)
            if not m:
                if s.strip(): raise AsmError('cannot read: ' + s.strip())
                continue
            wd = m.group(1); rest = s[m.end():].strip(); lw = wd.lower()
            if lw in self.MNEM:
                c = self.encode(lw, self.split(rest))
                if t is t0 and s is t and not self.hasequs: icache[raw] = c
                self.instr(c); continue
            w = wd.upper()
            if w == 'IF' or w == 'ELIF':
                if w == 'ELIF': # reached the end of a taken branch
                    while True:
                        i = self.if_skip(lines, i)
                        if self.word(lines[i][0]) == 'ENDC': i += 1; break
                        i += 1
                    continue
                cond = self.const(rest)
                while not cond:
                    j = self.if_skip(lines, i); k = self.word(lines[j][0]); i = j + 1
                    if k == 'ENDC' or k == 'ELSE': break
                    self.cur = lines[j][1:]; e = self.expand(self.strip(lines[j][0]))
                    if self.hasequs: e = self.equs(e)
                    cond = self.const(re.sub(r'^\s*ELIF', '', e, flags=re.I))
                continue
            if w == 'ELSE':
                while True:
                    i = self.if_skip(lines, i); k = self.word(lines[i][0]); i += 1
                    if k == 'ENDC': break
                continue
            if w == 'ENDC': continue
            if w == 'REPT' or w == 'FOR':
                j = self.block_end(lines, i, ('REPT', 'FOR'), 'ENDR')
                key = (id(lines), i, 'body'); body = self.blocks.get(key)
                if body is None: body = lines[i:j]; self.blocks[key] = body; self.keep.append(lines)
                i = j + 1
                oldu = getattr(self, 'uname', '')
                if w == 'REPT': it = range(self.const(rest)); var = None
                else:
                    a = self.split(rest); var = a[0].strip(); v = [self.const(x) for x in a[1:]]
                    it = range(*v)
                for x in it:
                    if var: self.define(var, 'var', x)
                    self.uniq += 1; self.uname = '_u%d' % self.uniq
                    if self.run(body): break
                else:
                    if var: self.define(var, 'var', it.stop if not it else it[-1] + it.step)
                self.uname = oldu
                continue
            if w == 'BREAK': self.depth -= 1; return 'BREAK'
            f = self.DIR.get(w)
            if f: f(self, rest, w); continue
            sy = self.syms.get(wd)
            if sy is not None and sy.kind == 'macro':
                olda, oldu, oldc = self.args, getattr(self, 'uname', ''), self.cur
                self.uniq += 1; self.uname = '_u%d' % self.uniq
                self.args = [x.strip().replace('\\,', ',') for x in self.split(rest)]
                self.trace.append((wd, self.cur))
                self.run(sy.val)
                self.trace.pop(); self.args, self.uname, self.cur = olda, oldu, oldc
                continue
            m = re.match(r'(EQUS|EQU|SET|RB|RW|RL|=|[-+*/%&|^]=|<<=|>>=)(.*)', rest, re.I | re.S)
            if m: self.define_line(wd, m.group(1).upper(), m.group(2).strip()); continue
            raise AsmError('unknown word "%s" (no instruction, directive or macro)' % wd)
        self.depth -= 1
        return None

    def label(self, name):
        p = self.pc()
        if p is None: raise AsmError('label "%s" outside of a section' % name)
        if name[0] == '.':
            if not self.scope: raise AsmError('local label "%s" before any global label' % name)
            name = self.scope + name
        elif '.' not in name: self.scope = name
        if name in self.syms: raise AsmError('"%s" is already defined' % name)
        self.syms[name] = Sym('label', p.size, p)
    def define(self, name, kind, val):
        o = self.syms.get(name)
        if o is not None:
            if kind == 'var' and o.kind == 'var': o.val = val; return
            if kind != 'redef' : raise AsmError('"%s" is already defined' % name)
        if kind == 'redef': kind = 'equs' if type(val) is str else 'equ'
        self.syms[name] = Sym(kind, val)
        if kind == 'equs': self.hasequs = True; self.icache.clear()
    def define_line(self, name, op, v, redef=False):
        if op == 'EQUS': self.define(name, 'redef' if redef else 'equs', self.string(v)); return
        if op == 'EQU':
            x = self.const(v); self.define(name, 'redef' if redef else 'equ', x); return
        if op in ('RB', 'RW', 'RL'):
            self.define(name, 'equ', self.rs); self.rs += (self.const(v) if v else 1) * {'RB': 1, 'RW': 2, 'RL': 4}[op]; return
        if op in ('=', 'SET'): self.define(name, 'var', self.const(v)); return
        self.define(name, 'var', self.const('%s %s (%s)' % (name, op[:-1], v)))

    # ---------- directives
    def d_def(self, r, w):
        m = re.match(r'(#?[\w$#@.]+)\s*(EQUS\b|EQU\b|SET\b|RB\b|RW\b|RL\b|<<=|>>=|[-+*/%&|^]=|=)(.*)', r, re.I | re.S)
        if not m: raise AsmError('cannot read DEF ' + r)
        self.define_line(m.group(1).lstrip('#'), m.group(2).upper(), m.group(3).strip(), w == 'REDEF')
    HEXL = re.compile(r'[\s$0-9A-Fa-f,]+$')
    def d_db(self, r, w):
        n = {'DB': 1, 'DW': 2, 'DL': 4}[w]
        a = self.split(r)
        if not a: self.skip(n); return
        self.need_sec()
        if len(a) > 3 and self.HEXL.match(r):
            try: v = [int(x[1:], 16) if x[0] == '$' else int(x) for x in map(str.strip, a)]
            except (ValueError, IndexError): v = None
            if v and max(v) < 1 << (8 * n) and '$ ' not in r: self.emit(b''.join(x.to_bytes(n, 'little') for x in v)); return
        k = {1: 'b', 2: 'w', 4: 'l'}[n]; p = self.pc(); st = p.size
        for x in a:
            e = self.expr(x.strip()); c = e.const
            if c is None and ('"' in x or 'STR' in x.upper()):
                try: v = e.f()
                except Unresolved: v = None
                if type(v) is str:
                    self.emit(b''.join((y & ((1 << 8 * n) - 1)).to_bytes(n, 'little') for y in self.mapstr(v))); continue
            self.value(k, e, n, p.size - st)
    def d_ds(self, r, w):
        a = self.split(r)
        if not a: raise AsmError('DS without a size')
        m = re.match(r'\s*ALIGN\s*\[(.*)\]\s*$', a[0], re.I)
        if m:
            x = [self.const(y) for y in self.split(m.group(1))]; al = 1 << x[0]; of = x[1] if len(x) > 1 else 0
            p = self.pc(); base = p.addr if p.addr is not None else p.alignofs
            if p.addr is None and p.align < x[0]:
                if p.size == 0: p.align, p.alignofs = x[0], of; return
                raise AsmError('ALIGN inside a section that is not aligned itself')
            n = (of - (base + p.size)) % al
        else: n = self.const(a[0])
        if len(a) == 1: self.skip(n); return
        if n < 0: raise AsmError('DS with a negative size')
        try: pat = bytes(self.const(x) & 255 for x in a[1:])
        except AsmError:
            for i in range(n): self.value('b', self.expr(a[1 + i % (len(a) - 1)].strip()), 1)
            return
        self.need_sec(); self.emit((pat * (n // len(pat) + 1))[:n])
    def d_align(self, r, w):
        x = [self.const(y) for y in self.split(r)]; of = x[1] if len(x) > 1 else 0; p = self.pc()
        if p.addr is not None:
            if (p.addr + p.size - of) % (1 << x[0]): raise AsmError('ALIGN failed at $%04X' % (p.addr + p.size))
        elif p.align <= x[0]:
            if p.align and (p.alignofs + p.size - of) % (1 << p.align): raise AsmError('ALIGN does not fit')
            p.align, p.alignofs = x[0], (of - p.size) % (1 << x[0])
        elif (p.alignofs + p.size - of) % (1 << x[0]): raise AsmError('ALIGN does not fit')
    def mksec(self, r):
        mod = ''
        m = re.match(r'(UNION|FRAGMENT)\b(.*)', r, re.I | re.S)
        if m: mod = m.group(1).upper(); r = m.group(2)
        a = self.split(r)
        if len(a) < 2: raise AsmError('SECTION "name", TYPE')
        name = self.string(a[0].strip())
        m = re.match(r'\s*(\w+)\s*(?:\[(.*)\])?\s*$', a[1])
        if not m or m.group(1).upper() not in TYPES: raise AsmError('unknown section type ' + a[1])
        typ = m.group(1).upper(); addr = self.const(m.group(2)) if m.group(2) else None
        bank = None; al = of = 0; lo, hi, b0, b1, rom = TYPES[typ]
        for x in a[2:]:
            m = re.match(r'\s*(BANK|ALIGN)\s*\[(.*)\]\s*$', x, re.I)
            if not m: raise AsmError('cannot read ' + x)
            if m.group(1).upper() == 'BANK': bank = self.const(m.group(2))
            else:
                v = [self.const(y) for y in self.split(m.group(2))]; al = v[0]; of = v[1] if len(v) > 1 else 0
        if addr is not None and not lo <= addr < hi: raise AsmError('address $%04X is not in %s' % (addr, typ))
        if bank is not None and not b0 <= bank <= b1: raise AsmError('bank %d is not in %s' % (bank, typ))
        old = self.byname.get(name)
        if old is not None:
            if not mod or old.mod != mod: raise AsmError('section "%s" exists already (%s:%d)' % ((name,) + old.where))
            if addr is not None and old.addr is None: old.addr = addr; old.cap = hi - addr
            if bank is not None: old.bank = bank
            if mod == 'UNION': old.__class__ = Section; self.unionofs.append((old, old.size));
            return old
        s = Section(name, typ, addr, bank, al, of, mod, self.cur)
        self.sections.append(s); self.byname[name] = s
        return s
    def d_section(self, r, w):
        self.endunion()
        s = self.mksec(r)
        if s.mod == 'UNION' and s.size: self.umax = s.size; s.size = 0
        self.sec = s; self.lsec = None; self.scope = ''
    umax = 0
    def endunion(self):
        if self.sec is not None and self.sec.mod == 'UNION': self.sec.size = max(self.sec.size, self.umax); self.umax = 0
    def d_load(self, r, w):
        self.need_sec()
        if self.lsec: raise AsmError('LOAD inside LOAD')
        self.lsec = self.mksec(r); self.lsave = self.scope
    def d_endl(self, r, w):
        if not self.lsec: raise AsmError('ENDL without LOAD')
        self.lsec = None; self.scope = self.lsave
    def d_union(self, r, w):
        if w == 'UNION': self.ustack.append([self.sec.size, self.sec.size]); return
        if not self.ustack: raise AsmError(w + ' without UNION')
        u = self.ustack[-1]; u[1] = max(u[1], self.sec.size)
        if w == 'NEXTU': self.sec.size = u[0]
        else: self.sec.size = u[1]; self.ustack.pop()
    ustack = []
    def d_pushs(self, r, w):
        self.secstack.append((self.sec, self.lsec, self.scope))
        self.sec = self.lsec = None
        if r: self.d_section(r, w)
    def d_pops(self, r, w):
        if not self.secstack: raise AsmError('POPS without PUSHS')
        self.sec, self.lsec, self.scope = self.secstack.pop()
    def d_incbin(self, r, w):
        a = self.split(r); p = self.find(self.string(a[0].strip()))
        with open(p, 'rb') as f: b = f.read()
        st = self.const(a[1]) if len(a) > 1 else 0
        if st > len(b): raise AsmError('INCBIN starts behind the end of the file')
        if len(a) > 2:
            ln = self.const(a[2])
            if st + ln > len(b): raise AsmError('INCBIN: file has only %d bytes' % len(b))
            b = b[st:st + ln]
        else: b = b[st:]
        self.emit(b)
    def d_include(self, r, w):
        c = self.cur; p = self.find(self.string(r)); self.run(self.load(p)); self.cur = c
    def d_charmap(self, r, w):
        a = self.split(r)
        self.cmap[self.string(a[0].strip())] = [self.const(x) for x in a[1:]]
    def d_newcharmap(self, r, w):
        a = [x.strip() for x in self.split(r)]
        self.cmap = self.charmaps[a[0]] = dict(self.charmaps[a[1]]) if len(a) > 1 else {}
    def d_setcharmap(self, r, w):
        if r.strip() not in self.charmaps: raise AsmError('no charmap ' + r)
        self.cmap = self.charmaps[r.strip()]
    def d_print(self, r, w):
        for x in self.split(r):
            v = self.expr(x.strip()).f(); sys.stdout.write(v if type(v) is str else self.fmtval('', v))
        if w == 'PRINTLN': sys.stdout.write('\n')
    def d_assert(self, r, w):
        a = self.split(r); lvl = 'FATAL'
        if a[0].strip().upper() in ('WARN', 'FAIL', 'FATAL'): lvl = a.pop(0).strip().upper()
        e = self.expr(a[0].strip()); msg = self.string(a[1].strip()) if len(a) > 1 else a[0]
        try: v = self.num(e.f()); ok = bool(v)
        except Unresolved:
            if w == 'STATIC_ASSERT': raise AsmError('STATIC_ASSERT is not constant')
            p = self.pc(); self.asserts.append((e, p, p.size if p else 0, self.scope, self.cur, lvl, msg, len(self.anon))); return
        if not ok:
            if lvl == 'WARN': self.warn('assertion failed: ' + msg)
            else: raise AsmError('assertion failed: ' + msg)
    def d_fail(self, r, w): raise AsmError(self.string(r) if r else 'FAIL')
    def d_warn(self, r, w): self.warn(self.string(r))
    def d_none(self, r, w): pass
    def d_rs(self, r, w): self.rs = self.const(r) if w == 'RSSET' else 0
    def d_purge(self, r, w):
        for x in self.split(r): self.syms.pop(x.strip(), None)
        self.icache.clear()
    def d_shift(self, r, w):
        if self.args is None: raise AsmError('SHIFT outside of a macro')
        n = self.const(r) if r else 1; self.args = self.args[n:]
    def d_pushc(self, r, w):
        self.cmapstack.append(self.cmap)
        if r: self.d_setcharmap(r, w)
    def d_popc(self, r, w): self.cmap = self.cmapstack.pop()
    def d_stray(self, r, w): raise AsmError(w + ' without a beginning')
    DIR = {'DEF': d_def, 'REDEF': d_def, 'DB': d_db, 'DW': d_db, 'DL': d_db, 'DS': d_ds, 'ALIGN': d_align, 'SECTION': d_section, 'ENDSECTION': d_none,
           'LOAD': d_load, 'ENDL': d_endl, 'UNION': d_union, 'NEXTU': d_union, 'ENDU': d_union, 'PUSHS': d_pushs, 'POPS': d_pops,
           'INCBIN': d_incbin, 'INCLUDE': d_include, 'CHARMAP': d_charmap, 'NEWCHARMAP': d_newcharmap, 'SETCHARMAP': d_setcharmap,
           'PUSHC': d_pushc, 'POPC': d_popc, 'PRINT': d_print, 'PRINTLN': d_print, 'ASSERT': d_assert, 'STATIC_ASSERT': d_assert, 'FAIL': d_fail, 'WARN': d_warn,
           'EXPORT': d_none, 'GLOBAL': d_none, 'OPT': d_none, 'PUSHO': d_none, 'POPO': d_none, 'RSSET': d_rs, 'RSRESET': d_rs, 'PURGE': d_purge,
           'SHIFT': d_shift, 'ENDM': d_stray, 'ENDR': d_stray}

    # ---------- link
    def link(self):
        used = {}
        def free(typ, bank, a, n):
            r = {'ROM0': 'ROM', 'ROMX': 'ROM', 'WRAM0': 'WRAM', 'WRAMX': 'WRAM'}.get(typ, typ)
            for (s, e, nm) in used.get((r, bank), ()):
                if a < e and a + n > s: return e, nm
            return None
        def put(s):
            r = {'ROM0': 'ROM', 'ROMX': 'ROM', 'WRAM0': 'WRAM', 'WRAMX': 'WRAM'}.get(s.type, s.type)
            if s.size: used.setdefault((r, s.bank), []).append((s.addr, s.addr + s.size, s.name))
        def rank(s): return (s.addr is None, s.bank is None, s.align == 0, -s.size)
        for s in sorted(self.sections, key=rank):
            lo, hi, b0, b1, rom = TYPES[s.type]
            self.cur = s.where
            for bank in ([s.bank] if s.bank is not None else range(b0, b1 + 1)):
                if s.addr is not None:
                    f = free(s.type, bank, s.addr, s.size)
                    if f:
                        if s.bank is not None: raise AsmError('section "%s" ($%04X, %d bytes, bank %d) overlaps "%s"' % (s.name, s.addr, s.size, bank, f[1]))
                        continue
                    if s.addr + s.size > hi: raise AsmError('section "%s" runs over $%04X' % (s.name, hi))
                    s.bank = bank; put(s); break
                a = lo; al = 1 << s.align
                while True:
                    a += (s.alignofs - a) % al
                    if a + s.size > hi: a = None; break
                    f = free(s.type, bank, a, s.size)
                    if not f: break
                    a = f[0]
                if a is not None: s.addr, s.bank = a, bank; put(s); break
            else: raise AsmError('no room for section "%s" (%s, %d bytes)' % (s.name, s.type, s.size))
        self.linking = True; errs = 0
        for (kind, e, sec, at, psec, pofs, scope, snap, cur, anon, cmap) in self.patches:
            self.cur, self.pscope, self.ppc, self.psnap, self.panon, self.cmap = cur, scope, (psec, pofs), snap, anon, cmap
            try:
                b = self.store(kind, self.num(e.f()), psec.addr + pofs + 2)
                sec.data[at:at + len(b)] = b
            except AsmError as x:
                errs += 1
                if errs <= 25: sys.stderr.write('error: %s: %s\n' % (self.place(), x))
        self.psnap = None
        for (e, p, o, scope, cur, lvl, msg, anon) in self.asserts:
            self.cur, self.pscope, self.ppc, self.panon = cur, scope, (p, o), anon
            if not self.num(e.f()):
                if lvl == 'WARN': self.warn('assertion failed: ' + msg)
                else: errs += 1; sys.stderr.write('error: %s: assertion failed: %s\n' % (self.place(), msg))
        if errs: sys.stderr.write('%d errors\n' % errs); sys.exit(1)

    LOGO = bytes.fromhex('CEED6666CC0D000B03730083000C000D0008111F8889000EDCCC6EE6DDDDD999BBBB67636E0EECCCDDDC999FBBB9333E')
    def image(self, fill, title, mbc, ram, cgb):
        top = max([1] + [s.bank for s in self.sections if s.rom and s.size]) + 1
        n = 2
        while n < top: n *= 2
        img = bytearray([fill]) * (n * 0x4000)
        for s in self.sections:
            if s.rom and s.size:
                o = s.addr if s.type == 'ROM0' else s.bank * 0x4000 + s.addr - 0x4000
                img[o:o + s.size] = s.data
        entry = any(s.type == 'ROM0' and s.addr <= 0x100 < s.addr + s.size for s in self.sections if s.size)
        if not entry:
            sys.stderr.write('warning: nothing at the entry point $0100\n'); img[0x100:0x104] = b'\x00\xC3\x50\x01'
        for s in self.sections:
            if s.type == 'ROM0' and s.size and s.addr < 0x150 and s.addr + s.size > 0x104 and any(s.data[max(0, 0x104 - s.addr):0x150 - s.addr]):
                sys.stderr.write('warning: section "%s" has bytes in the header $0104-$014F, they are overwritten\n' % s.name)
        img[0x104:0x134] = self.LOGO
        img[0x134:0x150] = bytes(0x1C)
        t = title.upper().encode('ascii', 'replace')[:11]; img[0x134:0x134 + len(t)] = t
        img[0x143] = cgb; img[0x144:0x146] = b'00'; img[0x147] = mbc; img[0x148] = n.bit_length() - 2; img[0x149] = ram
        img[0x14A] = 1; img[0x14B] = 0x33
        x = 0
        for b in img[0x134:0x14D]: x = x - b - 1 & 255
        img[0x14D] = x
        g = sum(img) - img[0x14E] - img[0x14F] & 0xFFFF
        img[0x14E:0x150] = g.to_bytes(2, 'big')
        return img

def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument('src', nargs='+'); ap.add_argument('-o', default='out.gbc'); ap.add_argument('-s', '--sym'); ap.add_argument('-m', '--map')
    ap.add_argument('-I', action='append', default=[]); ap.add_argument('-D', action='append', default=[])
    ap.add_argument('-t', '--title', default='POCKETSIGN'); ap.add_argument('--mbc', default='0x19'); ap.add_argument('--ram', default='0')
    ap.add_argument('--fill', default='0'); ap.add_argument('--cgb', default='0xC0')
    o = ap.parse_args(); A = Asm()
    sys.setrecursionlimit(20000)
    A.incdirs = ['.'] + o.I; A.fill = int(o.fill, 0)
    for d in o.D:
        k, _, v = d.partition('='); A.define(k, 'equ', int(v or '1', 0))
    for k, v in (('__RGBDS_MAJOR__', 0), ('__RGBDS_MINOR__', 9), ('__RGBDS_PATCH__', 0)): A.define(k, 'equ', v)
    try:
        for f in o.src:
            A.incdirs.append(os.path.dirname(os.path.abspath(f)))
            A.run(A.load(f)); A.endunion(); A.sec = A.lsec = None; A.scope = ''
        if A.secstack: A.warn('PUSHS without POPS')
        A.link()
        img = A.image(A.fill, o.title, int(o.mbc, 0), int(o.ram, 0), int(o.cgb, 0))
    except (AsmError, Unresolved, ZeroDivisionError, OSError, RecursionError) as x:
        sys.stderr.write('error: %s: %s\n' % (A.place(), x if str(x) else type(x).__name__))
        for nm, c in reversed(A.trace[-6:]): sys.stderr.write('   in macro %s called at %s:%d\n' % (nm, c[0], c[1]))
        sys.exit(1)
    with open(o.o, 'wb') as f: f.write(img)
    if o.sym:
        L = sorted((s.sec.bank, s.sec.addr + s.val, n) for n, s in A.syms.items() if s.kind == 'label')
        with open(o.sym, 'w') as f:
            f.write('; made by asm.py\n' + ''.join('%02x:%04x %s\n' % x for x in L))
    if o.map:
        with open(o.map, 'w') as f:
            for s in sorted(A.sections, key=lambda s: (list(TYPES).index(s.type), s.bank, s.addr)):
                f.write('%-5s bank %3d  $%04X-$%04X  %5d  %s\n' % (s.type, s.bank, s.addr, s.addr + max(s.size, 1) - 1, s.size, s.name))
    rom = sum(s.size for s in A.sections if s.rom)
    sys.stderr.write('%s: %d banks (%d KiB), %d bytes used\n' % (o.o, len(img) // 0x4000, len(img) // 1024, rom))
if __name__ == '__main__': main()
