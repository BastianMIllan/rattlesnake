#!/usr/bin/env python3
"""The finished signer.gbc, driven like a person would drive it, from the title to the signature, in one run per message.
  python3 check/joined.py [REAL.bin]      (after ./build.sh)
For every message: the words are read off the PICTURES of all pages (check/screen.py) and compared, words and colours, with the text that the
Lean program gives on the PC for the same bytes; then A is held, and the signature on the screen and the one that comes back over the link
port are compared byte by byte with `cryptography`. Damaged messages must end on the REFUSED screen with the reader's reason, and the
routine Sign must never run, whatever is pressed."""
import collections, hashlib, os, random, shutil, struct, subprocess, sys, tempfile, time
from multiprocessing import Pool
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); W = R + "/build"
sys.path[:0] = [R + "/check", W + "/ui", W + "/lean/test"]
import screen, demos, link
from damage import hurt, load
from sol import *
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
ROM, GB, READER = R + "/signer.gbc", W + "/tools/gb", W + "/lean/.lake/build/bin/reader"
KEY = Ed25519PrivateKey.from_private_bytes(bytes(range(32)))
GAP = 240                     # pictures (4 s) for each page: a new part of the text can take 2.6 s, a press in that time is lost
IDLE = 5000                   # bytes with nothing in them until the choice screen is there
RAM = None
SHM = "/dev/shm" if os.path.isdir("/dev/shm") else None

def lean(m, d):
    open(d + "/m", "wb").write(m)
    L = subprocess.run([READER, "show", d + "/m"], capture_output=True, text=True, check=True).stdout.split("\n")
    return int(L[0].split()[1]), [(int(l[0]), l[3:].ljust(20)) for l in L[1:] if l]

def with_test_key(m):
    """the same message with the TEST KEY in the place of the first signer"""
    if m[0] == 0x81: at = 42
    else:
        at = 4 if m[0] & 0x80 else 3
        while m[at] & 0x80: at += 1
        at += 1
    return m[:at] + TEST_PUB + m[at+32:]

def test_key_signs(m):
    """is the TEST KEY one of the signers (only for messages that the reader takes)"""
    if m[0] == 0x81: n, at = m[1], 42
    else:
        at = 1 if m[0] & 0x80 else 0; n = m[at]; at += 3
        while m[at] & 0x80: at += 1
        at += 1
    return any(m[at+32*i:at+32*i+32] == TEST_PUB for i in range(n))

def run(d, frames, keys, serial, shots):
    a = [GB, ROM, "--frames", str(frames), "--keys", ",".join(keys), "--serial-out", d + "/so", "--watch", "Sign"]
    if serial is not None: open(d + "/si", "wb").write(serial); a += ["--serial-in", d + "/si"]
    if RAM: a += ["--ram", RAM]
    for f, n in shots: a += ["--png", "%d:%s/%s.png" % (f, d, n)]
    r = subprocess.run(a, capture_output=True, text=True, timeout=900)
    signs = int(r.stdout.split("watch Sign: ")[1].split()[0])
    return r, signs, open(d + "/so", "rb").read()

def one(job):
    """-> (kind, what happened, None or what is wrong, rows compared, pictures read)"""
    global RAM
    kind, m, src, raw = job[:4]; RAM = job[4] if len(job) > 4 else None      # RAM: what stands in it at power-on (another seed of random bytes, or zero)
    d = tempfile.mkdtemp(dir=SHM)
    try: return play(d, kind, m, src, raw)
    except Exception as e: return (kind, "error", repr(e), 0, 0)
    finally: shutil.rmtree(d, ignore_errors=True)

def play(d, kind, m, src, raw):
    if src is None:                                          # over the link port
        f = raw if raw is not None else link.frame(m)
        start = ["60:START:5"]; t0 = 150 + (IDLE + len(f)) // 34 + 400
    else:                                                    # demo number src
        f = None; start = ["60:START:5"] + ["%d:DOWN:4" % (90 + 12*i) for i in range(src)] + ["%d:A:5" % (100 + 12*src)]; t0 = 100 + 12*src + 120
    serial = lambda frames: bytes(IDLE) + (f or b"") + bytes(frames * 40)
    if raw is not None:                                      # a frame that was damaged on its way: never read, never signed
        frames = t0 + 900
        r, signs, so = run(d, frames, start + ["%d:A:200" % (t0 + 50), "%d:START:5" % (t0 + 300), "%d:A:300" % (t0 + 400)], serial(frames), [(50, "title"), (t0, "a")])
        t = [x[0] for x in screen.read(d + "/a.png")]
        heard = "LINK ERROR" in t[0]; quiet = "CHOOSE" in t[0] and ("LISTENING" in t[15] or "RECEIVING" in t[15])
        wrong = None if signs == 0 and link.answer(so) is None and (heard or quiet) and r.returncode == 0 and "HW-WARNING" not in r.stderr else (t, signs)
        return (kind, "LINK ERROR shown" if heard else "not taken as a message", wrong, 0, 2)
    code, rows = lean(m, d)
    if code:                                                 # refused by the Lean program: the device must refuse too
        frames = t0 + 1100
        k = ["%d:A:200" % (t0 + 60), "%d:START:5" % (t0 + 300), "%d:A:300" % (t0 + 400)] if src is None else ["%d:DOWN:20" % (t0 + 20), "%d:RIGHT:20" % (t0 + 45)]
        r, signs, so = run(d, frames, start + k, serial(frames), [(50, "title"), (t0, "a")])
        t = screen.read(d + "/a.png"); w = " ".join(x[0].strip() for x in t)
        a = link.answer(so) if src is None else (2, code, TEST_PUB, bytes(64))
        good = (" REFUSED " in t[0][0] and "warn" in t[0][1] and "THIS CAN'T BE SIGNED." in " ".join(w.split()) and t[15][0].split()[:2] == ["CODE", str(code)]
                and signs == 0 and a == (2, code, TEST_PUB, bytes(64)) and r.returncode == 0 and "HW-WARNING" not in r.stderr)
        return (kind, "refused, code %d" % code, None if good else ([x[0] for x in t], signs, a, code), 0, 2)
    pages = max(0, -(-(len(rows) - 15) // 14)) + 1; mine = test_key_signs(m)
    keys = start + ["%d:RIGHT:4" % (t0 + GAP*p) for p in range(pages - 1)]
    shots = [(50, "title")] + [(t0 + GAP*(p + 1) - 245, "p%d" % p) for p in range(pages)]
    end = t0 + GAP*pages; keys += ["%d:A:130" % end]
    if not mine: keys += ["%d:B:5" % (end + 300)]
    frames = end + 130 + (900 if not mine else 1400 if len(m) <= 1300 else 3200)
    r, signs, so = run(d, frames, keys, serial(frames), shots + [(frames - 1, "last")])
    bad = []; seen = [0] * len(rows); warned = False
    if screen.read(d + "/title.png")[17][0] != "TEST KEY PRESS START": bad.append("no title")
    for p in range(pages):
        t = screen.read(d + "/p%d.png" % p); top = min(14*p, max(0, len(rows) - 15))
        for y in range(15):
            if top + y < len(rows):
                st, tx = rows[top + y]; seen[top + y] += 1
                if t[1+y][0] != tx or screen.STYLE[st] not in t[1+y][1]: bad.append(("row", top + y, t[1+y], (st, tx)))
                warned |= st == 6
            elif t[1+y][0].strip(): bad.append(("row behind the end", t[1+y]))
        if t[0][0] != (" WARNING    TEST KEY" if warned else " READ ALL   TEST KEY"): bad.append(("bar", p, t[0][0]))
        foot = " MORE BELOW     B NO" if p < pages - 1 else "HOLD A: SIGN    B NO" if mine else "NOT A SIGNER: B BACK"
        if t[17][0] != foot: bad.append(("foot", p, t[17][0]))
    if not all(seen): bad.append("a row was never on the screen")
    last = [x[0] for x in screen.read(d + "/last.png")]; a = link.answer(so)
    if r.returncode or "HW-WARNING" in r.stderr: bad.append(("emulator", r.returncode, r.stderr[:300]))
    if mine:
        want = KEY.sign(m)
        words = lambda a, b: "".join(x[1:19].strip() for x in last[a:b])
        if signs != 1: bad.append(("Sign ran", signs))
        if last[0] != " SIGNED     TEST KEY" or words(6, 11) != b58enc(want) or words(13, 16) != b58enc(TEST_PUB): bad.append(("signed screen", last))
        if a != (0, 0, TEST_PUB, want): bad.append(("answer over the link port", a))
        done = "signed"
    else:
        if signs or a != (2, 255, TEST_PUB, bytes(64)): bad.append(("not our key, but", signs, a))
        done = "read, TEST KEY is no signer, not signed"
    return (kind, done, bad[:3] or None, sum(seen), pages + 2)

def power_cut():
    """RAM can survive a short time without power. Here it holds the finished state of ANOTHER key at power-on; the signature must still be the one of the TEST KEY."""
    d = tempfile.mkdtemp(dir=SHM); m = demos.sol; wrong = 0
    try:
        open(d + "/seed", "wb").write(b"\x77" * 32)
        for b in (3, 4): subprocess.run([GB, ROM, "--call", "SetSeed", "--reg", "hl=C200", "--poke", "C200:" + d + "/seed", "--pokeb", "wTick:0000", "--peek", "%d/D000:4096:%s/w%d" % (b, d, b)], check=True, capture_output=True)
        assert Ed25519PrivateKey.from_private_bytes(b"\x77" * 32).public_key().public_bytes_raw() == open(d + "/w3", "rb").read()[0x40:0x60]
        a = [GB, ROM, "--frames", "2300", "--keys", "60:START:5,100:A:5,220:RIGHT:200,440:A:130", "--serial-in", d + "/si", "--serial-out", d + "/so"]
        open(d + "/si", "wb").write(bytes(2300 * 40))
        for b in (3, 4): a += ["--poke", "%d/D000:%s/w%d" % (b, d, b)]
        subprocess.run(a, check=True, capture_output=True); r = link.answer(open(d + "/so", "rb").read())
        return r == (0, 0, TEST_PUB, KEY.sign(m)), r
    finally: shutil.rmtree(d, ignore_errors=True)

def second_message():
    """While message A is on the screen the computer sends message B again and again, until the end. What gets signed must be A, and the screens must show A."""
    d = tempfile.mkdtemp(dir=SHM); A = demos.sol; B = demos.build(None, [demos.transfer("thief", 999_000_000_000)]); right = 0
    try:
        want = lean(A, d)[1]; f = link.frame(A); t0 = 150 + (IDLE + len(f)) // 34 + 100
        for shift in range(8):                               # other distances between the frames, so that they fall into other moments
            keys = ["60:START:5"] + ["%d:RIGHT:4" % (t0 + 60 * p) for p in range(1, 6)] + ["%d:A:130" % (t0 + 500 + 7 * shift)]; frames = t0 + 1800
            serial = bytes(IDLE) + f + bytes(13 * shift) + (link.frame(B) + bytes(shift)) * (frames * 40 // (len(B) + 8 + shift))
            r, signs, so = run(d, frames, keys, serial, [(t0 + 40, "a"), (t0 + 450, "z"), (frames - 1, "s")])
            first = [x[0] for x in screen.read(d + "/a.png")][1:16]; end = [x[0] for x in screen.read(d + "/z.png")][1:16]; last = [x[0] for x in screen.read(d + "/s.png")]
            sig = "".join(x[1:19].strip() for x in last[6:11])
            right += signs == 1 and link.answer(so) == (0, 0, TEST_PUB, KEY.sign(A)) and sig == b58enc(KEY.sign(A)) and first == [t for _, t in want[:15]] and end == [t for _, t in want[-15:]]
        return right == 8, right
    finally: shutil.rmtree(d, ignore_errors=True)

def main():
    real = load(sys.argv[1] if len(sys.argv) > 1 else R + "/check/real90.bin"); name = lambda m: "v1" if m[0] == 0x81 else "v0" if m[0] == 0x80 else "legacy"
    jobs = [("demo", m, i, None) for i, (_, m) in enumerate(demos.DEMOS)]
    jobs += [("real " + name(m) + ", TEST KEY as first signer", with_test_key(m), None, None) for m in real]
    jobs += [("real " + name(m) + ", as it is", m, None, None) for m in real]
    rnd = random.Random(30)
    n = int(os.environ.get("DAMAGE", 4))
    jobs += [("damaged " + name(m), hurt(rnd, with_test_key(m)), None, None) for m in real for _ in range(n)]
    if os.environ.get("ONLY") == "sign": jobs = [j for j in jobs if "TEST KEY" in j[0]]
    jobs = [j for j in jobs if len(j[1]) <= 4096]
    for m in real if os.environ.get("ONLY") != "sign" else []:   # one bit of the frame flips on the way
        f = bytearray(link.frame(with_test_key(m))); f[rnd.randrange(len(f))] ^= 1 << rnd.randrange(8); jobs.append(("bit flipped on the link", m, None, bytes(f)))
    jobs = [j if len(j[1]) or j[3] else (j[0], b"\0", None, None) for j in jobs]
    if os.environ.get("ONLY") != "sign": jobs += [("other bytes in RAM at power-on", with_test_key(real[k * 17 % len(real)]), None, None, "zero" if k == 0 else str(1000 + k)) for k in range(24)]
    t = time.time()
    with Pool(4) as p: res = p.map(one, jobs, chunksize=1)
    print("signer.gbc SHA-256", hashlib.sha256(open(ROM, "rb").read()).hexdigest())
    kinds = collections.OrderedDict()
    for x in res: kinds.setdefault(x[0], []).append(x)
    for k, xs in kinds.items():
        c = collections.Counter(x[1] for x in xs if x[2] is None)
        print("%-42s %3d of %3d right | %s | %d rows on %d pictures" % (k, sum(x[2] is None for x in xs), len(xs), ", ".join("%s: %d" % y for y in sorted(c.items())), sum(x[3] for x in xs), sum(x[4] for x in xs)))
    bad = [(j, x) for j, x in zip(jobs, res) if x[2] is not None]
    ok, r = power_cut(); print("another key left in RAM at power-on: ", "forgotten, the signature is the one of the TEST KEY" if ok else "WRONG %s" % (r,))
    ok2, n2 = second_message(); print("another message sent all the time while the first is read and signed:  %d of 8 runs show and sign the first one" % n2); ok = ok and ok2
    print("ALL: %d runs from the title on, %d right, %d wrong; %d messages signed, every signature = `cryptography`; %d rows compared with Lean; %.0f s" % (
        len(res), len(res) - len(bad), len(bad), sum(x[1] == "signed" and x[2] is None for x in res), sum(x[3] for x in res), time.time() - t))
    for j, x in bad[:12]: print("WRONG", x[0], x[1], str(x[2])[:900], "length", len(j[1]))
    sys.exit(bool(bad) or not ok)
if __name__ == "__main__": main()
