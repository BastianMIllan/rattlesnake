"""Damaged copies of real messages: a few bytes changed, put in, taken out or cut off, most of them where the lengths and counts stand.
damage.py SEED HOW-MANY OUT IN...   (every file: u16 length, message, and so on)"""
import random, sys


def messages(name):
    d = open(name, "rb").read(); i = 0
    while i + 2 <= len(d):
        n = d[i] + 256 * d[i + 1]; yield d[i + 2:i + 2 + n]; i += 2 + n


def places(b):
    """Where the lengths, counts and versions of this message stand."""
    def count(i):
        v = s = 0
        while True:
            x = b[i]; v |= (x & 127) << s; i += 1; s += 7
            if x < 128: return v, i
    try:
        p = list(range(min(5, len(b))))
        if b[0] == 129: return p + list(range(8)) + [40, 41]
        i = 4 if b[0] & 128 else 3
        k, j = count(i); p += range(i, j); i = j + 32 * k + 32
        calls, j = count(i); p += range(i, j); i = j
        for _ in range(calls):
            p.append(i); i += 1
            for _ in range(2):
                n, j = count(i); p += list(range(i, j)) + list(range(j, min(j + n, len(b)))); i = j + n
        return p + list(range(i, min(i + 3, len(b))))
    except IndexError:
        return [0, 1, 2, 3]


if __name__ == "__main__":
    r = random.Random(int(sys.argv[1])); M = [m for f in sys.argv[4:] for m in messages(f) if len(m) < 900]
    with open(sys.argv[3], "wb") as f:
        for _ in range(int(sys.argv[2])):
            b = bytearray(r.choice(M)); P = places(b)
            for _ in range(r.choice((1, 1, 1, 2, 3))):
                i = min(r.choice(P) if r.random() < .85 else r.randrange(len(b)), len(b) - 1); w = r.random()
                if w < .6: b[i] = r.choice((0, 1, 2, 3, 4, 5, 7, 8, 127, 128, 129, 130, 255, b[i] ^ 1, (b[i] + 1) & 255, (b[i] - 1) & 255, r.randrange(256)))
                elif w < .75: b[i:i] = bytes([r.choice((0, 1, 128, 255, r.randrange(256)))])
                elif w < .9 and len(b) > 1: del b[i]
                elif len(b) > 1: del b[r.randrange(1, len(b)):]
                if not b: b = bytearray(b"\0")
            f.write(len(b).to_bytes(2, "little") + b)
