"""ML-DSA-44 in plain Python, written from the text of FIPS 204: key generation, signing and
verification. Its answers are compared with those of the proved program.

    python3 -I ref44.py MLDSACLI SEED COUNT

makes COUNT signatures and about eleven changed copies of each. The numbers of algorithms are those
of FIPS 204. It is slow and it is not for real keys."""

import collections
import hashlib
import random
import subprocess
import sys
import time

Q = 8380417
D = 13
TAU = 39
GAMMA1 = 1 << 17
GAMMA2 = (Q - 1) // 88
K = L = 4
BETA = 78
OMEGA = 80
CT = 32  # bytes of c~


def H(data, n):
    return hashlib.shake_256(data).digest(n)


# Algorithms 41 and 42: NTT and its inverse. Appendix B: zetas[i] = 1753^BitRev8(i).
ZETAS = [pow(1753, int(f"{i:08b}"[::-1], 2), Q) for i in range(256)]


def ntt(w):
    w = list(w)
    m = 0
    size = 128
    while size >= 1:
        for start in range(0, 256, 2 * size):
            m += 1
            for j in range(start, start + size):
                t = ZETAS[m] * w[j + size] % Q
                w[j], w[j + size] = (w[j] + t) % Q, (w[j] - t) % Q
        size //= 2
    return w


def inverse_ntt(w):
    w = list(w)
    m = 256
    size = 1
    while size < 256:
        for start in range(0, 256, 2 * size):
            m -= 1
            for j in range(start, start + size):
                a, b = w[j], w[j + size]
                w[j], w[j + size] = (a + b) % Q, -ZETAS[m] * (a - b) % Q
        size *= 2
    return [8347681 * x % Q for x in w]


def rej_ntt_poly(seed):
    """Algorithm 30"""
    n = 1200
    stream = hashlib.shake_128(seed).digest(n)
    a = []
    at = 0
    while len(a) < 256:
        if at + 3 > len(stream):
            n *= 2
            stream = hashlib.shake_128(seed).digest(n)
        x = stream[at] | stream[at + 1] << 8 | (stream[at + 2] & 127) << 16
        at += 3
        if x < Q:
            a.append(x)
    return a


MATRICES = {}


def expand_a(rho):
    """Algorithm 32"""
    if rho not in MATRICES:
        MATRICES[rho] = [[rej_ntt_poly(rho + bytes([s, r])) for s in range(L)] for r in range(K)]
    return MATRICES[rho]


def sample_in_ball(seed):
    """Algorithm 29"""
    stream = H(seed, 8 + 1200)
    signs = int.from_bytes(stream[:8], "little")
    at = 8
    c = [0] * 256
    for i in range(256 - TAU, 256):
        while stream[at] > i:
            at += 1
        j = stream[at]
        at += 1
        c[i] = c[j]
        c[j] = -1 if signs >> (i + TAU - 256) & 1 else 1
    return c


def pack(values, bits):
    x = 0
    for i, v in enumerate(values):
        x |= v << bits * i
    return x.to_bytes(len(values) * bits // 8, "little")


def unpack(data, bits):
    x = int.from_bytes(data, "little")
    return [x >> bits * i & ((1 << bits) - 1) for i in range(256)]


def decompose(r):
    """Algorithm 36"""
    r %= Q
    r0 = r % (2 * GAMMA2)
    if r0 > GAMMA2:
        r0 -= 2 * GAMMA2
    return (0, r0 - 1) if r - r0 == Q - 1 else ((r - r0) // (2 * GAMMA2), r0)


def centred(x):
    x %= Q
    return x - Q if x > Q // 2 else x


def use_hint(h, r):
    """Algorithm 40"""
    r1, r0 = decompose(r)
    if not h:
        return r1
    return (r1 + 1) % 44 if r0 > 0 else (r1 - 1) % 44


def hint_bit_unpack(y):
    """Algorithm 21"""
    h = [[0] * 256 for _ in range(K)]
    index = 0
    for i in range(K):
        if y[OMEGA + i] < index or y[OMEGA + i] > OMEGA:
            return None
        first = index
        while index < y[OMEGA + i]:
            if index > first and y[index - 1] >= y[index]:
                return None
            h[i][y[index]] = 1
            index += 1
    return None if any(y[index:OMEGA]) else h


def times_matrix(A, v):
    return [[sum(A[r][s][n] * v[s][n] for s in range(L)) % Q for n in range(256)] for r in range(K)]


def formatted(message, context):
    return bytes([0, len(context)]) + context + message


def verify(pk, message, context, signature):
    """Algorithms 3 and 8. None is the standard's error for a context that is too long."""
    if len(context) > 255:
        return None
    if len(pk) != 1312 or len(signature) != 2420:
        return False
    rho = pk[:32]
    t1 = [unpack(pk[32 + 320 * i : 352 + 320 * i], 10) for i in range(K)]
    c_tilde = signature[:CT]
    z = [[GAMMA1 - x for x in unpack(signature[CT + 576 * i : CT + 576 * i + 576], 18)] for i in range(L)]
    h = hint_bit_unpack(signature[CT + 576 * L :])
    if h is None:
        return False
    mu = H(H(pk, 64) + formatted(message, context), 64)
    c = ntt(sample_in_ball(c_tilde))
    Az = times_matrix(expand_a(rho), [ntt(p) for p in z])
    w1 = b""
    for r in range(K):
        t = ntt([x << D for x in t1[r]])
        w = inverse_ntt([(Az[r][n] - c[n] * t[n]) % Q for n in range(256)])
        w1 += pack([use_hint(h[r][n], w[n]) for n in range(256)], 6)
    return norm(z) < GAMMA1 - BETA and H(mu + w1, CT) == c_tilde


def norm(polynomials):
    return max(abs(x) for p in polynomials for x in p)


def rej_bounded_poly(seed):
    """Algorithm 31"""
    a = []
    for byte in H(seed, 600):
        for half in (byte & 15, byte >> 4):
            if half < 15 and len(a) < 256:
                a.append(2 - half % 5)
    assert len(a) == 256
    return a


def keygen(xi):
    """Algorithm 6"""
    seeds = H(xi + bytes([K, L]), 128)
    rho, rho_prime, key = seeds[:32], seeds[32:96], seeds[96:]
    s1 = [rej_bounded_poly(rho_prime + bytes([r, 0])) for r in range(L)]
    s2 = [rej_bounded_poly(rho_prime + bytes([r + L, 0])) for r in range(K)]
    As1 = times_matrix(expand_a(rho), [ntt(p) for p in s1])
    t1, t0 = [], []
    for r in range(K):
        t = [(a + b) % Q for a, b in zip(inverse_ntt(As1[r]), s2[r])]
        low = [v % (1 << D) for v in t]  # Algorithm 35
        low = [v - (1 << D) if v > 1 << D - 1 else v for v in low]
        t0.append(low)
        t1.append([v - l >> D for v, l in zip(t, low)])
    pk = rho + b"".join(pack(p, 10) for p in t1)
    return pk, (rho, key, H(pk, 64), s1, s2, t0)


def sign(sk, message, context, rnd, only_norm_wrong=False):
    """Algorithms 2 and 7. With only_norm_wrong, a signature that is right except that z is too large."""
    rho, key, tr, s1, s2, t0 = sk
    A = expand_a(rho)
    s1, s2, t0 = ([ntt(p) for p in v] for v in (s1, s2, t0))
    mu = H(tr + formatted(message, context), 64)
    rho_prime = H(key + rnd + mu, 64)
    kappa = 0
    while True:
        y = [[GAMMA1 - x for x in unpack(H(rho_prime + (kappa + r).to_bytes(2, "little"), 576), 18)] for r in range(L)]
        kappa += L
        w = [inverse_ntt(p) for p in times_matrix(A, [ntt(p) for p in y])]
        c_tilde = H(mu + b"".join(pack([decompose(v)[0] for v in p], 6) for p in w), CT)
        c = ntt(sample_in_ball(c_tilde))

        def times_c(p):
            return [centred(v) for v in inverse_ntt([a * b % Q for a, b in zip(c, p)])]

        z = [[a + b for a, b in zip(y[r], times_c(s1[r]))] for r in range(L)]
        if (norm(z) >= GAMMA1 - BETA) != only_norm_wrong:
            continue
        if only_norm_wrong and norm(z) > GAMMA1 - 1:  # bytes can't hold it
            continue
        cs2 = [times_c(p) for p in s2]
        r = [[a - b for a, b in zip(w[i], cs2[i])] for i in range(K)]
        if max(abs(decompose(v)[1]) for p in r for v in p) >= GAMMA2 - BETA:
            continue
        ct0 = [times_c(p) for p in t0]
        if norm(ct0) >= GAMMA2:
            continue
        h = [[int(decompose(v)[0] != decompose(v + t)[0]) for v, t in zip(r[i], ct0[i])] for i in range(K)]
        if sum(map(sum, h)) > OMEGA:
            continue
        hint = bytearray(OMEGA + K)  # Algorithm 20
        index = 0
        for i in range(K):
            for j in range(256):
                if h[i][j]:
                    hint[index] = j
                    index += 1
            hint[OMEGA + i] = index
        return c_tilde + b"".join(pack([GAMMA1 - v for v in p], 18) for p in z) + bytes(hint)


def proved(program, cases):
    """The proved program's answers to (pk, message, context, signature)."""
    lines = [" ".join(["verify 44"] + [field.hex() for field in case]) for case in cases]
    out = subprocess.run([program], input="\n".join(lines) + "\n", capture_output=True, text=True).stdout.split()
    assert len(out) == len(cases) and set(out) <= {"valid", "invalid"}, "the program did not answer every case"
    return [answer == "valid" for answer in out]


def main():
    program, seed, count = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    R = random.Random(seed)
    cases = []
    start = time.time()

    def add(kind, pk, message, context, signature, expected=None):
        mine = verify(pk, message, context, signature)
        assert expected is None or mine == expected, (kind, mine)
        cases.append((kind, (pk, message, context, signature), bool(mine)))

    def flip(data, low, high):
        data = bytearray(data)
        bit = R.randrange(low * 8, high * 8)
        data[bit // 8] ^= 1 << bit % 8
        return bytes(data)

    for n in range(count):
        if n % 8 == 0:
            pk, sk = keygen(R.randbytes(32))
        m = R.randbytes(R.choice([0, 1, 31, 32, 33, 135, 136, 137, 200, R.randrange(0, 700)]))
        c = R.randbytes(R.choice([0, 0, 1, 16, 254, 255, R.randrange(256)]))
        s = sign(sk, m, c, R.randbytes(32))
        add("signed", pk, m, c, s, True)
        add("one bit of c~ changed", pk, m, c, flip(s, 0, 32))
        add("one bit of z changed", pk, m, c, flip(s, 32, 2336))
        add("one bit of the hint changed", pk, m, c, flip(s, 2336, 2420))
        add("one bit of the key changed", flip(pk, 0, 1312), m, c, s)
        add("last byte of the context moved to the message", pk, (c + m)[len(c) - 1 :] if c else m + b"\0", c[:-1], s)
        add("context of 256 bytes", pk, m, R.randbytes(256), s)

        hint = bytearray(s[2336:])
        ends = [0] + list(hint[80:84])
        rows = [i for i in range(4) if ends[i + 1] - ends[i] >= 2]
        if rows:
            a = ends[R.choice(rows)]
            changed = bytearray(hint)
            changed[a], changed[a + 1] = changed[a + 1], changed[a]
            add("hint out of order", pk, m, c, s[:2336] + bytes(changed), False)
            changed = bytearray(hint)
            changed[a + 1] = changed[a]
            add("the same hint twice", pk, m, c, s[:2336] + bytes(changed), False)
        if ends[4] < 80:
            changed = bytearray(hint)
            changed[79] = R.randrange(1, 256)
            add("last unused byte of the hint not 0", pk, m, c, s[:2336] + bytes(changed), False)
            changed = bytearray(hint)
            changed[ends[4]] = 1
            add("first unused byte of the hint not 0", pk, m, c, s[:2336] + bytes(changed), False)
        changed = bytearray(hint)
        changed[80 + R.randrange(4)] = R.choice([0, 81, 255, 80])
        add("a count of the hint changed", pk, m, c, s[:2336] + bytes(changed))
        if n % 4 == 0:
            add("signed, but z too large", pk, m, c, sign(sk, m, c, R.randbytes(32), True), False)
        if n % 4 == 1:
            add("random bytes", R.randbytes(1312), m, c, R.randbytes(2336) + bytes(84))

    table = collections.Counter()
    differences = 0
    for (kind, case, mine), other in zip(cases, proved(program, [case for _, case, _ in cases])):
        table[kind, "valid" if mine else "invalid"] += 1
        if mine != other:
            differences += 1
            print("DIFFERENT:", kind, "Python", mine, "proved program", other, *[field.hex() for field in case])
    for (kind, answer), number in sorted(table.items()):
        print(f"{number:6} {answer:8}{kind}")
    valid = sum(mine for _, _, mine in cases)
    print(f"{len(cases)} cases, {valid} valid, {differences} differences, {time.time() - start:.0f} s")
    sys.exit(differences != 0)


if __name__ == "__main__":
    main()
