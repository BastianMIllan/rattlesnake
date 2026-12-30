#!/usr/bin/env python3
"""Draws everything the Game Boy shows: own font, small tiles, title picture. Standard library only.
Writes font.2bpp (95 characters from 32 on), small.2bpp, title.2bpp (360 tiles), previews as PNG with --png."""
import math, os, struct, sys, zlib
H = os.path.dirname(os.path.abspath(__file__))
PAL = [(10, 5, 6), (104, 16, 20), (190, 38, 36), (240, 226, 204)]

def png(name, px, scale=3):
    h, w = len(px), len(px[0]); raw = b""
    for r in px:
        line = b"".join(bytes(PAL[c]) * scale for c in r); raw += (b"\0" + line) * scale
    ch = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(name, "wb").write(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", w*scale, h*scale, 8, 2, 0, 0, 0)) + ch(b"IDAT", zlib.compress(raw)) + ch(b"IEND", b""))

def tile(rows):
    out = b""
    for r in rows:
        lo = hi = 0
        for c in r: lo = lo << 1 | c & 1; hi = hi << 1 | c >> 1
        out += bytes([lo, hi])
    return out

def load_font():
    g = {}; L = open(H + "/font.txt").read().split("\n"); i = 0
    while i < len(L):
        if L[i].startswith("="):
            chars = L[i][1:]
            rows = [L[i+1+r].split() for r in range(8)]
            for k, c in enumerate(chars):
                g[c] = [[1 if x == "#" else 0 for x in rows[r][k]] for r in range(8)]
                assert all(len(x) == 5 for x in g[c]), c
            i += 9
        else: i += 1
    assert len(g) == 95, len(g)
    return g
FONT = load_font()

# ---------- title picture ----------
W, HH, SS = 160, 144, 4
class Canvas:
    """light value 0..1 per fine pixel, plus a tint: 0 = red ink, 1 = off-white ink"""
    def __init__(s): s.v = [[0.0]*(W*SS) for _ in range(HH*SS)]; s.t = [[0]*(W*SS) for _ in range(HH*SS)]
    def put(s, x, y, v, t):
        if 0 <= x < W*SS and 0 <= y < HH*SS: s.v[y][x] = v; s.t[y][x] = t

def body(c, pts, rad, pattern=True, phase=0.0):
    """pts: list of (x, y); rad: function of the arc position 0..1. Later points lie on top."""
    total = 0; acc = [0]
    for a, b in zip(pts, pts[1:]): total += math.dist(a, b); acc.append(total)
    for k in range(len(pts)-1):
        (x0, y0), (x1, y1) = pts[k], pts[k+1]
        L = math.dist(pts[k], pts[k+1]) or 1e-6; tx, ty = (x1-x0)/L, (y1-y0)/L; nx, ny = -ty, tx
        r = rad(acc[k]/total)
        n = max(1, int(L*SS*1.5))
        for j in range(n):
            f = j/n; s = acc[k] + f*L; cx = x0+(x1-x0)*f; cy = y0+(y1-y0)*f
            m = int(r*SS*1.5)
            for q in range(-m, m+1):
                d = q/m; x = cx+nx*d*r; y = cy+ny*d*r
                if abs(d) > 0.86: v, t = 0.0, 0
                else:
                    light = (-nx*d*0.45 - ny*d*0.9)           # light from above and left
                    shade = 0.55 + 0.6*light + 0.25*math.sqrt(1-d*d)
                    u = ((s+phase)/11.0) % 1.0; dia = abs(u-0.5)*2 + abs(d)*0.95
                    if pattern and dia < 0.62: v, t = 0.10 + 0.25*shade, 0
                    elif pattern and dia < 0.86: v, t = 0.35+shade*0.75, 1
                    else:
                        # engraving: fine lines across the body, thicker where it is dark
                        lines = 0.5+0.5*math.cos((s + 1.2*d*d)*math.pi*2/2.6)
                        v, t = (0.72*shade + 0.3) if lines < 0.35+shade*0.75 else 0.18, 0
                c.put(int(x*SS), int(y*SS), v, t)

def poly(c, pts, v, t):
    ys = [p[1] for p in pts]
    for y in range(int(min(ys)*SS), int(max(ys)*SS)+1):
        fy = (y+0.5)/SS; xs = []
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]+pts[:1]):
            if (y0 <= fy) != (y1 <= fy): xs.append(x0+(fy-y0)*(x1-x0)/(y1-y0))
        xs.sort()
        for a, b in zip(xs[::2], xs[1::2]):
            for x in range(int(a*SS), int(b*SS)+1): c.put(x, y, v(x/SS, fy) if callable(v) else v, t)

def disc(c, x, y, r, v, t, sy=1.0):
    for j in range(int((y-r*sy)*SS), int((y+r*sy)*SS)+1):
        for i in range(int((x-r)*SS), int((x+r)*SS)+1):
            if (i/SS-x)**2+((j/SS-y)/sy)**2 <= r*r: c.put(i, j, v(i/SS, j/SS) if callable(v) else v, t)

def spline(P, n=24):
    out = []
    Q = [P[0]] + P + [P[-1]]
    for i in range(1, len(Q)-2):
        for k in range(n):
            t = k/n; a, b, d, e = Q[i-1], Q[i], Q[i+1], Q[i+2]
            out.append(tuple(0.5*((2*b[m])+(-a[m]+d[m])*t+(2*a[m]-5*b[m]+4*d[m]-e[m])*t*t+(-a[m]+3*b[m]-3*d[m]+e[m])*t**3) for m in (0, 1)))
    return out + [P[-1]]

def snake(c):
    cx = 80
    # rattle: tail comes up behind, at the right
    tail = spline([(104, 116), (122, 112), (132, 100), (131, 88), (128, 80)])
    body(c, tail, lambda s: 5.0-2.2*s, True)
    x, y = 128, 79
    for k in range(6):
        a = -0.25+0.05*k; r = 4.2-0.42*k
        disc(c, x, y, r+0.9, 0.0, 0, 0.62)
        disc(c, x, y, r, lambda i, j, y=y: 0.95 if j < y+0.3 else 0.5, 1, 0.55)
        x += math.sin(a)*3.4; y -= 3.3
    # three coils, lowest first; every coil: back half, then front half
    for ry, rx, h, r in ((10.5, 46, 119, 8.6), (9, 37, 108, 8.0), (7, 27, 98.5, 7.2)):
        back = [(cx+rx*math.cos(a), h-ry*math.sin(a)) for a in [math.pi*k/60 for k in range(61)]]
        front = [(cx-rx*math.cos(a), h+ry*math.sin(a)) for a in [math.pi*k/90 for k in range(91)]]
        body(c, back, lambda s: r*0.92, True, 3)
        body(c, front, lambda s: r, True)
    # neck and head
    neck = spline([(96, 97), (88, 101), (74, 97), (68, 88), (76, 79), (86, 73), (84, 63), (74, 58.5)])
    body(c, neck, lambda s: 7.4-2.4*s, True, 4)
    head(c, 73, 57)

def head(c, x, y):
    # head looking to the left, seen from the side
    up = [(12, -5), (6, -8), (-3, -7.5), (-11, -4.5), (-17, -1.5), (-18.5, 1.2), (-17, 2.6), (-8, 3.0), (2, 4.2), (10, 5)]
    lo = [(9, 4), (1, 4.6), (-8, 4.4), (-14.5, 4.2), (-14, 6.4), (-7, 8.2), (2, 8.6), (9, 7)]
    P = lambda L, g=1.0: [(x+a*g, y+b*g) for a, b in L]
    poly(c, P(lo, 1.12), 0.0, 0); poly(c, P(up, 1.14), 0.0, 0)
    hatch = lambda i, j: 0.95 if ((i*0.8+j*1.7) % 2.7) < 1.5 - (j-y)*0.06 else 0.30
    poly(c, P(lo), lambda i, j: 0.9 if j < y+6.4 else 0.45, 1)
    poly(c, P(up), hatch, 0)
    # light line over the brow and dark band behind the eye
    poly(c, P([(11, -4.6), (6, -7.4), (-3, -6.9), (-11, -4.0), (-16.5, -1.2), (-11, -2.9), (-3, -5.6), (6, -6.0)]), 1.0, 1)
    poly(c, P([(-5, -0.4), (10, 2.2), (10, 4.2), (-4, 1.8)]), 0.05, 0)
    disc(c, x-6, y-1.8, 2.5, 0.0, 0); disc(c, x-6.2, y-1.9, 1.8, 1.0, 1); poly(c, [(x-6.6, y-3.6), (x-5.8, y-3.6), (x-5.8, y-0.2), (x-6.6, y-0.2)], 0.0, 0)
    disc(c, x-14.6, y-0.6, 0.7, 0.0, 0)
    # tongue
    for a, b, d, e in ((-17, 4, -25, 5.2), (-25, 5.2, -30, 3.2), (-25, 5.2, -29.5, 8.2)):
        for k in range(120):
            f = k/119; disc(c, x+a+(d-a)*f, y+b+(e-b)*f, 0.55, 0.85, 0)

def reduce(c):
    """fine pixels -> 4 colours: black, dark red, red, off-white"""
    B = [0.10, -0.06, -0.10, 0.06]
    px = [[0]*W for _ in range(HH)]
    for y in range(HH):
        for x in range(W):
            v = t = 0
            for j in range(SS):
                for i in range(SS):
                    v += c.v[y*SS+j][x*SS+i]; t += c.t[y*SS+j][x*SS+i]*c.v[y*SS+j][x*SS+i]
            v /= SS*SS; t /= SS*SS
            px[y][x] = 3 if t > 0.42 else 2 if v > 0.52 else 1 if v > 0.22 else 0
    return px

BIG = {  # 12 rows high, engraved capitals with serifs, 9 wide
"P": ["#######..",".##...##.",".##....##",".##....##",".##....##",".##...##.",".######..",".##......",".##......",".##......",".##......","####....."],
"O": ["..#####..",".##...##.","##.....##","##.....##","##.....##","##.....##","##.....##","##.....##","##.....##","##.....##",".##...##.","..#####.."],
"C": ["..#####.#",".##...###","##.....##","##......#","##.......","##.......","##.......","##.......","##......#","##.....##",".##...##.","..#####.."],
"K": ["####..###",".##...##.",".##..##..",".##.##...",".####....",".####....",".##.##...",".##..##..",".##..##..",".##...##.",".##...##.","####..###"],
"E": ["#########",".##....##",".##.....#",".##......",".##..#...",".#####...",".##..#...",".##......",".##......",".##.....#",".##....##","#########"],
"T": ["#########","##.###.##","#..###..#","...###...","...###...","...###...","...###...","...###...","...###...","...###...","...###...","..#####.."],
"S": ["..####.##",".##..####","##.....##","##......#","###......",".#####...","...#####.",".......##","#......##","##.....##","####..##.","##.####.."],
"I": [".######..","...##....","...##....","...##....","...##....","...##....","...##....","...##....","...##....","...##....","...##....",".######.."],
"G": ["..#####.#",".##...###","##.....##","##......#","##.......","##.......","##...####","##.....##","##.....##","##.....##",".##...###","..#####.#"],
"N": ["###...###",".##....#.",".###...#.",".####..#.",".#.##..#.",".#.##..#.",".#..##.#.",".#..##.#.",".#...###.",".#...###.",".#....##.","###....#."],
"R": ["#######..",".##...##.",".##....##",".##....##",".##...##.",".######..",".##.##...",".##..##..",".##..##..",".##...##.",".##...##.","####..###"]}

def big(px, text, y, adv=11):
    x = (W-len(text)*adv+2)//2
    for ch in text:
        if ch != " ":
            for r, row in enumerate(BIG[ch]):
                for rr in (0, 1) if False else (0,):
                    for k, q in enumerate(row):
                        if q == "#":
                            if px[y+r+1][x+k+1] == 0: px[y+r+1][x+k+1] = 1
            for r, row in enumerate(BIG[ch]):
                for k, q in enumerate(row):
                    if q == "#": px[y+r][x+k] = 3
        x += adv if ch != " " else 6

def small_text(px, s, x, y, col):
    for ch in s:
        for r in range(8):
            for k in range(5):
                if FONT[ch][r][k]: px[y+r][x+k+1] = col
        x += 8

def title():
    c = Canvas(); snake(c); px = reduce(c)
    px = px[4:] + [[0]*W for _ in range(4)]      # room for the bar in the last row
    assert not any(any(r) for r in px[HH-8:]), "snake reaches the bar"
    # frame like a banknote
    for x in range(2, W-2):
        px[2][x] = 2
        if x % 2: px[4][x] = 1
    for y in range(2, HH-8):
        px[y][2] = px[y][W-3] = 2
        if y % 2: px[y][4] = px[y][W-5] = 1
    big(px, "POCKET", 6); big(px, "SIGNER", 19)
    small_text(px, "by rattlesnake", 24, 32, 2)
    return px

# ---------- small tiles ----------
def T(s): return [[int(x) for x in r.replace(".", "0")] for r in s.split()]
def progress():
    """snake for the progress bar: body tile, 8 heads (0..7 pixels further), empty track, end of the tail"""
    period = 8
    # y centre 3..4; body wave
    def bodycol(x):
        cy = 3.5 + 1.2*math.sin(x*2*math.pi/8)
        col = [0]*8
        for y in range(8):
            d = abs(y-cy)
            if d <= 2.4: col[y] = 2
            if d <= 1.2: col[y] = 3 if x % 8 in (1, 2, 5, 6) else 1
        return col
    headcols = [ [0,0,2,2,2,2,0,0], [0,2,3,3,3,2,2,0], [0,2,3,3,3,3,2,0], [0,2,3,0,3,3,2,0], [0,2,3,3,3,3,2,0], [0,0,2,3,3,2,0,0], [0,0,0,2,2,0,0,0], [0,0,0,0,2,0,0,0] ]
    track = [[0,0,0,0,0,0,0,0]]*8
    trackcol = lambda x: [0,0,0,0,1 if x % 4 == 0 else 0,0,0,0]
    tail = lambda x: ([0,0,3,3,3,3,0,0] if x % 3 else [0,0,0,1,1,0,0,0]) if x < 8 else None
    def mk(f): cols = [f(x) for x in range(8)]; return [[cols[x][y] for x in range(8)] for y in range(8)]
    out = [mk(trackcol), mk(bodycol), mk(tail)]
    for k in range(8):   # two tiles: k pixels of body, then the head of 8 pixels, then track
        f = lambda x: bodycol(x) if x < k else headcols[x-k] if x < k+8 else trackcol(x)
        out.append(mk(f)); out.append(mk(lambda x: f(x+8)))
    return out
SMALL = progress() + [
    T("........ ...33... ..3333.. .333333. 33333333 ........ ........ ........"),   # 19 up
    T("........ ........ ........ 33333333 .333333. ..3333.. ...33... ........"),   # 20 down
    T("........ ........ ........ 22222222 ........ 11111111 ........ ........"),   # 21 rule
    T(".3...... .33..... .333.... .3333... .333.... .33..... .3...... ........"),   # 22 cursor
    T("33333333 33333333 33333333 33333333 33333333 33333333 33333333 33333333"),   # 23 full
    T("........ 33333333 ........ ........ ........ ........ 33333333 ........"),   # 24 empty meter
    T("........ 33333333 33333333 33333333 33333333 33333333 33333333 ........"),   # 25 full meter
    T("...33... ...33... ..3..3.. ..3..3.. .3.33.3. .3.33.3. 3......3 33333333"),   # 26 warning
]

def main():
    open(H+"/font.2bpp", "wb").write(b"".join(tile([[0]+[3*b for b in r]+[0, 0] for r in FONT[chr(c)]]) for c in range(32, 127)))
    open(H+"/small.2bpp", "wb").write(b"".join(tile(t) for t in SMALL))
    px = title()
    open(H+"/title.2bpp", "wb").write(b"".join(tile([px[y*8+j][x*8:x*8+8] for j in range(8)]) for y in range(18) for x in range(20)))
    if "--png" in sys.argv:
        png(H+"/preview-title.png", px, 4)
        f = [[0]*(16*8) for _ in range(8*6+8*4)]
        for c in range(32, 127):
            for r in range(8):
                for k in range(5): f[(c-32)//16*8+r][(c-32)%16*8+k+1] = 3*FONT[chr(c)][r][k]
        for i, t in enumerate(SMALL):
            for r in range(8): f[48+i//16*8+r][i%16*8:i%16*8+8] = t[r]
        png(H+"/preview-font.png", f, 6)
main()
