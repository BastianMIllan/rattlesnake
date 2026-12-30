"""Reads the words off a picture of the screen: every 8x8 cell is compared dot by dot with the font (src/ui/font.txt) in the colours
of the eight palettes. A cell that is no character comes back as '~'. So the test sees what a person sees, not the memory behind it."""
import os, struct, zlib
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RGB = lambda r, g, b: bytes(v << 3 | v >> 2 for v in (r, g, b))
BLACK, INK, RED, BAR, SEL, SELINK, DIM = RGB(1, 0, 1), RGB(30, 28, 25), RGB(27, 8, 7), RGB(13, 2, 3), RGB(24, 5, 5), RGB(31, 30, 28), RGB(19, 13, 12)
PAL = {"text": (BLACK, INK), "red": (BLACK, RED), "bar": (BAR, INK), "warn": (INK, BAR), "dim": (BLACK, DIM), "sel": (SEL, SELINK)}
STYLE = {1: "bar", 2: "sel", 3: "red", 4: "text", 5: "text", 6: "warn", 7: "dim"}      # colours of the reader's row styles

def glyphs():
    L = open(R + "/src/ui/font.txt").read().split("\n"); g = {}; i = 0
    while i < len(L):
        if L[i].startswith("="):
            rows = [L[i+1+r].split() for r in range(8)]
            for k, c in enumerate(L[i][1:]): g[c] = [rows[r][k] for r in range(8)]
            i += 9
        else: i += 1
    return g
CELL = {}
for ch, g in glyphs().items():
    for name, (paper, ink) in PAL.items():
        block = b"".join(paper + b"".join(ink if x == "#" else paper for x in row) + paper * 2 for row in g)
        c, p = CELL.setdefault(block, (ch, set())); assert c == ch, (c, ch); p.add(name)

def pixels(fn):
    b = open(fn, "rb").read(); assert b[:8] == b"\x89PNG\r\n\x1a\n"; p = 8; z = b""
    while p < len(b):
        n, t = struct.unpack(">I4s", b[p:p+8]); d = b[p+8:p+8+n]; p += 12 + n
        if t == b"IHDR": w, h = struct.unpack(">II", d[:8]); assert (w, h) == (160, 144)
        if t == b"IDAT": z += d
    raw = zlib.decompress(z); return [raw[y*481+1:(y+1)*481] for y in range(144)]

_rows = {}
def read(fn):
    """-> 18 rows of (20 characters, set of palettes that fit to every cell)"""
    px = pixels(fn); out = []
    for y in range(18):
        key = b"".join(px[8*y:8*y+8])
        if key not in _rows:
            txt = ""; pal = set(PAL)
            for x in range(20):
                c, p = CELL.get(b"".join(px[8*y+j][24*x:24*x+24] for j in range(8)), ("~", set(PAL))); txt += c; pal &= p
            _rows[key] = (txt, frozenset(pal))
            if len(_rows) > 200000: _rows.clear(); _rows[key] = (txt, frozenset(pal))
        out.append(_rows[key])
    return out

def to_png(px, scale, fn):
    """the same picture, enlarged without smoothing, small file (palette + deflate)"""
    cols = {}; rows = []
    for r in px: rows.append([cols.setdefault(r[3*x:3*x+3], len(cols)) for x in range(160)])
    assert len(cols) <= 256
    raw = b"".join((b"\0" + b"".join(bytes([c]) * scale for c in r)) * scale for r in rows)
    ch = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(fn, "wb").write(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", 160*scale, 144*scale, 8, 3, 0, 0, 0)) + ch(b"PLTE", b"".join(cols)) + ch(b"IDAT", zlib.compress(raw, 9)) + ch(b"IEND", b""))
