#!/usr/bin/env python3
"""Is every byte of a message visible?   python3 check/everybyte.py [HOW-MANY] [more message files]
One byte of a message is changed. Then the message must be refused, or the rows on the screen must be other ones. If the rows stay the same, the device
hides a difference between two messages. Lean specification on the PC (the cartridge's program is proven to give the same text).
Left out are messages in which the same account stands twice: there two numbers mean the same address. The network refuses such transactions."""
import collections, os, random, re, struct, subprocess, sys, tempfile
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); W = R + "/build"
sys.path[:0] = [W + "/ui", W + "/lean/test"]
import demos
from damage import load, save
from multiprocessing import Pool
READER = W + "/lean/.lake/build/bin/reader"

def rows(t):
    """a byte 1..7 begins a row and gives its style; 20 characters are a row; behind the last one stand spaces"""
    out = []
    for p in re.findall(b"[\1-\7][^\1-\7]*", t):
        for i in range(1, max(len(p), 2), 20): out.append(p[:1] + p[i:i+20].ljust(20))
    return out

def twice(t):
    """does an account stand twice in the message?"""
    k = re.findall(b"\3KEY [^\5]*\5([^\1-\7]*)", t[t.rindex(b"\1DETAILS"):])
    for n, a, w, r in re.findall(b"\1LOOKUP TABLE (\\d+)\5([^\3]*)\3WRITABLE ENTRIES\4([^\3]*)\3READ-ONLY ENTRIES\4([^\1]*)", t): k += [(a, e) for e in (w + r).split()]
    return len(set(k)) < len(k)

def ask(job):
    m, places, seed = job; rnd = random.Random(seed); ms = [m]
    for p in places: b = bytearray(m); b[p] ^= rnd.choice([1, 2, 4, 8, 16, 32, 64, 128, rnd.randrange(1, 256)]); ms.append(bytes(b))
    f = tempfile.NamedTemporaryFile(dir="/dev/shm" if os.path.isdir("/dev/shm") else None, delete=False).name; save(f, ms)
    d = subprocess.run([READER, "spec", f], capture_output=True, check=True).stdout; os.unlink(f); i = 0; t = []
    while i < len(d): c, n = struct.unpack_from("<BI", d, i); t.append((c, d[i+5:i+5+n])); i += 5 + n
    assert len(t) == len(ms) and t[0][0] == 0
    if twice(t[0][1]): return None
    first = rows(t[0][1]); return [("refused" if c else "other rows" if rows(x) != first else "SAME ROWS", m.hex(), p) for (c, x), p in zip(t[1:], places)]

def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 100000; D = tempfile.mkdtemp()
    subprocess.run([sys.executable, W + "/lean/test/known.py", "10", D + "/known"], check=True, capture_output=True); bad = 0
    sets = [("the 5 demos that can be signed, every byte", [m for i, (_, m) in enumerate(demos.DEMOS) if i != 5], 0), ("90 real messages, every byte", load(R + "/check/real90.bin"), 0), ("known instructions, places by chance", load(D + "/known"), n)]
    sets += [("more real messages, places by chance", load(f), n) for f in sys.argv[2:]]; os.unlink(D + "/known"); os.rmdir(D)
    for name, ms, k in sets:
        rnd = random.Random(5); jobs = [(m, list(range(len(m))) if not k else [rnd.randrange(len(m)) for _ in range(max(1, k // len(ms)))], i) for i, m in enumerate(ms)]
        with Pool(4) as p: res = p.map(ask, jobs, chunksize=1)
        out = sum(r is None for r in res); res = sum((r for r in res if r), []); c = collections.Counter(r[0] for r in res); same = [r for r in res if r[0] == "SAME ROWS"]; bad += len(same)
        print("%-43s %4d messages, %6d changes: %s%s" % (name, len(ms) - out, len(res), ", ".join("%s %d" % x for x in sorted(c.items())), " (left out: %d messages with an account that stands twice)" % out if out else ""))
        for _, m, p in same[:8]: print("   byte", p, "of", m[:2 * p], "[" + m[2*p:2*p+2] + "]", m[2*p+2:2*p+60])
    print("every changed byte is seen" if not bad else "%d CHANGES ARE NOT SEEN" % bad); sys.exit(bool(bad))
main()
