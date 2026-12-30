#!/usr/bin/env python3
"""Drives a ROM in ../tools/gb and checks screens, answers and signatures.   uitest.py ROM [--stub] [--sign-frames N]"""
import os, subprocess, sys, tempfile, random
from sol import *
import link, demos
H = os.path.dirname(os.path.abspath(__file__)); GB = H + "/../tools/gb"
rom = sys.argv[1]; STUB = "--stub" in sys.argv
SF = int(sys.argv[sys.argv.index("--sign-frames") + 1]) if "--sign-frames" in sys.argv else 900
READING = (" READ ALL   TEST KEY", " WARNING    TEST KEY")
T = tempfile.mkdtemp(); ok = bad = 0

def run(frames, keys="", serial=None, pngs=(), extra=()):
    a = [GB, rom, "--frames", str(frames), "--peek", "5/D000:1152:" + T + "/map", "--peek", "C0F0:16:" + T + "/x", "--serial-out", T + "/so"]
    if keys: a += ["--keys", keys]
    if serial is not None: open(T + "/si", "wb").write(serial); a += ["--serial-in", T + "/si"]
    for f, n in pngs: a += ["--png", "%s:%s" % (f, n)]
    r = subprocess.run(a + list(extra), capture_output=True, text=True, timeout=600)
    m = open(T + "/map", "rb").read()
    txt = ["".join(chr(c - 96) if 128 <= c <= 222 else "~" for c in m[y*32:y*32+20]) for y in range(18)]
    return r, txt, open(T + "/so", "rb").read()

def check(name, cond, more=""):
    global ok, bad
    if cond: ok += 1
    else: bad += 1; print("WRONG:", name, more)

def menu(n): return ["60:START:5"] + ["%d:DOWN:4" % (90 + 12*i) for i in range(n)] + ["%d:A:5" % (100 + 12*n)]
def b58_rows(t, a, b): return "".join(x[1:19].strip() for x in t[a:b])

PRE = 5000   # idle bytes before the frame: the title is gone by then (about 34 bytes in a picture)
def sent(f, before=b"", behind=0): return bytes(PRE) + before + f + bytes(behind)
def at(n): return 150 + (PRE + n) // 34       # picture after which n bytes behind the pause are over

def link_tests():
    m = demos.sol; f = link.frame(m); t0 = at(len(f)) + 40
    go = "60:START:5,%d:DOWN:1050," % t0; end = t0 + 1100; pad = (end + 200 + SF) * 40
    for name, before in (("clean", b""), ("noise before", bytes(range(1, 256)) + b"RTRTXRRTX"), ("broken frame before", f[:4] + b"\x05\x00abcdeXX")):
        r, t, so = run(end + 200 + SF, "60:START:5" if "broken" in name else go + "%d:A:130" % end, sent(f, before, pad))
        a = link.answer(so)
        if name == "broken frame before":   # the error is shown and the second frame isn't taken behind the person's back
            check("link: " + name, a is None and "LINK ERROR" in t[0], t); continue
        good = a and a[0] == 0 and (a[3] == bytes(range(1, 65)) if STUB else link.signature_ok(m, a[2], a[3])[0])
        check("link: signed, " + name, good, (a, t))
        check("link: screen says sent, " + name, "LINK: SENT" in t[16], t)
    r, t, so = run(end + 200, go + "%d:B:5" % end, sent(f, b"", pad)); a = link.answer(so)
    check("link: B gives status 1 and no signature", a and a[0] == 1 and a[3] == bytes(64), (a, t))
    rnd = random.Random(1)
    for i in range(12):                    # one bit wrong somewhere behind the magic
        g = bytearray(f); k = rnd.randrange(6 if i else 4, len(g)); g[k] ^= 1 << rnd.randrange(8)
        if k < 6: g = bytearray(f[:4] + b"\x01\x00" + f[6:])
        r, t, so = run(t0 + 100, "60:START:5", sent(bytes(g), b"", pad))
        check("link: damaged frame %d" % i, "LINK ERROR" in t[0] and link.answer(so) is None, (k, t))
    for n in (0, 4097, 65535):
        r, t, so = run(t0 + 100, "60:START:5", sent(b"RTX1" + n.to_bytes(2, "little") + bytes(50), b"", 9000))
        check("link: length %d" % n, "LINK ERROR" in t[0] and "LENGTH" in t[4], t)
    r, t, so = run(t0 + 300, "60:START:5", sent(f[:100], b"", 0))    # stops in the middle: listens again after two seconds
    check("link: half a frame", "LISTENING" in t[15], t)
    other = demos.build(None, [(demos.SYS, [(made_up("somebody else"), True, True), (TEST_PUB, False, True)], demos.u32(2) + demos.u64(5))], payer=made_up("somebody else"))
    for name, x, want in (("other signer", other, 255),):
        g = link.frame(x); r, t, so = run(end + 200, go + "%d:A:140" % end, sent(g, b"", pad))
        check("link: %s can't be signed" % name, "NOT A SIGNER" in t[17] and link.answer(so) is None, t)
        r, t, so = run(end + 200, go + "%d:B:5" % end, sent(g, b"", pad)); a = link.answer(so)
        check("link: %s, answer" % name, a and a[0] == 2 and a[1] == want and a[3] == bytes(64), (a, t))
    big = demos.build(None, [demos.transfer("friend", 7), (demos.MEMO, [(TEST_PUB, True, False)], b"")])
    n = 4096 - len(big) - 1; big = demos.build(None, [demos.transfer("friend", 7), (demos.MEMO, [(TEST_PUB, True, False)], bytes(33 + i % 90 for i in range(n)))])
    assert len(big) == 4096
    g = link.frame(big); t1 = at(len(g)) + (60 if STUB else 600); L = 7000; SB = SF + (0 if STUB else 2500)
    r, t, so = run(t1 + L + 200 + SB, "60:START:5,%d:RIGHT:%d,%d:A:130" % (t1, L, t1 + L + 20), sent(g, b"", (t1 + L + 200 + SB) * 40))
    a = link.answer(so)
    check("link: 4096 bytes signed", a and a[0] == 0 and (STUB or link.signature_ok(big, a[2], a[3])[0]), (a, t))
    open(H + "/demos/big.bin", "wb").write(big)

HEADS = {" CHOOSE     TEST KEY", " READING    TEST KEY", " READ ALL   TEST KEY", " WARNING    TEST KEY", " REFUSED    TEST KEY", " SIGNING    TEST KEY", " SIGNED     TEST KEY"}
def monkey_tests(n=60):
    """random buttons: without a press of A longer than 119 pictures nothing is ever signed, and every screen stays a known one"""
    signed = 0
    for i in range(n):
        rnd = random.Random(i); f = 60; k = ["60:START:5"]; long = i % 3 == 0
        while f < 5000:
            f += rnd.randrange(8, 40); b = rnd.choice(["A", "A", "B", "UP", "DOWN", "DOWN", "RIGHT", "RIGHT", "LEFT", "START", "SELECT"])
            d = rnd.randrange(2, 100) if not long else rnd.choice([5, 60, 180]); k.append("%d:%s:%d" % (f, b, d)); f += d
        r, t, so = run(5200, ",".join(k), extra=("--watch", "Sign"))
        n_sign = int(r.stdout.split("watch Sign: ")[1].split()[0]); signed += n_sign > 0
        check("buttons %d: screen" % i, r.returncode == 0 and (t[0] in HEADS or t[17] == "TEST KEY PRESS START"), (r.returncode, t[0]))
        if not long: check("buttons %d: Sign never runs" % i, n_sign == 0, n_sign)
    print("random buttons:", n, "runs, signer ran in", signed, "of the", (n + 2) // 3, "runs with long presses")

if __name__ == "__main__":
    P = os.environ.get("PNGDIR"); pic = lambda *l: [(f, P + "/" + n + ".png") for f, n in l] if P else ()
    # 1. title and choice
    r, t, _ = run(50, pngs=pic((49, "s-title"))); check("title", t[17] == "TEST KEY PRESS START", t)
    for i, (n, m) in enumerate(demos.DEMOS):
        # 2. every demo: open, scroll to the end, hold A for more than two seconds
        base = 130 + 12*i
        K = menu(i); end = base + 1100
        r, t, _ = run(base + 60, ",".join(K), pngs=pic((base + 59, "s-demo%d" % (i+1))))
        if i == 5:
            check(n + " refused", "REFUSED" in t[0], t); 
            r, t, _ = run(end + 400, ",".join(K + ["%d:DOWN:900" % base, "%d:A:200" % end]))
            check(n + " never signs", "SIGNED" not in "".join(t[:3]).replace("SIGNED.", "") , t); continue
        check(n + " opens", t[0] in READING, t)
        # signing before the last page was seen must not work
        r, t, _ = run(base + 400, ",".join(K + ["%d:A:300" % (base + 20)]))
        check(n + " no signing on page 1", t[0] in READING and "MORE" in t[17], t)
        r, t, _ = run(end, ",".join(K + ["%d:DOWN:1050" % base]), pngs=pic(("end", "s-end%d" % (i+1))))
        check(n + " end reached", "HOLD A: SIGN" in t[17], t)
        r, t, _ = run(end + 200, ",".join(K + ["%d:DOWN:1050" % base, "%d:A:110" % end]))
        check(n + " 110 frames of A are not enough", t[0] in READING, t)
        r, t, _ = run(end + 200, ",".join(K + ["%d:DOWN:1050" % base, "%d:B:5" % end]))
        check(n + " B refuses", "REFUSED" in t[0] and "NOTHING" in t[8], t)
        r, t, so = run(end + 130 + SF, ",".join(K + ["%d:DOWN:1050" % base, "%d:A:130" % end]),
            pngs=pic((end + 60, "s-hold%d" % (i+1)), (end + 130 + SF//3, "s-signing%d" % (i+1)), ("end", "s-done%d" % (i+1))))
        sig, pub = b58_rows(t, 6, 11), b58_rows(t, 13, 16)
        check(n + " signed screen", "SIGNED" in t[0], t)
        try: s = b58dec(sig, 64); k = b58dec(pub)
        except Exception as e: s = k = b""
        check(n + " key on the screen", k == TEST_PUB, pub)
        if STUB: check(n + " stub bytes", s == bytes(range(1, 65)), sig)
        else: g = link.signature_ok(m, k, s); check(n + " signature on the screen", g[0], g[1])
    if not STUB:                             # twice in a row: the second time the signer has its key already
        K = "60:START:5,100:A:5,130:DOWN:300,560:A:130,1500:B:5,1530:DOWN:4,1545:A:5,1600:DOWN:500,2150:A:130"
        r, t, so = run(3100, K); g = link.signature_ok(demos.token, b58dec(b58_rows(t, 13, 16)), b58dec(b58_rows(t, 6, 11), 64)) if "SIGNED" in t[0] else (0, t)
        check("a second signature after the first", g[0], g[1])
    link_tests(); monkey_tests()
    print(ok, "right,", bad, "wrong"); sys.exit(bad != 0)
