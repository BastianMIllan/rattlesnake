// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// Ed25519 signature checks on a graphics card, one signature per thread. A signature (R, S) of the message M under the key A is right exactly if
//   A is the encoding of a point (y may be p or more) that is not of small order,
//   S < L,
//   R is not of small order, and
//   the canonical encoding of [S]B - [k]A is R, byte for byte, with k = SHA-512(R, A, M) mod L.
// That is `verify_strict` of ed25519-dalek. There is no factor 8 anywhere: k is the one number below L, because for a key with a part of small order
// k and k + L give different points.
//
// Two programs run one after the other: `check` leaves the point in fractions (x/z, y/z), `finish` divides, 16 signatures at a time, and compares.

#include "field.h"

FN u32 me(void) { return __nvvm_read_ptx_sreg_ctaid_x() * __nvvm_read_ptx_sreg_ntid_x() + __nvvm_read_ptx_sreg_tid_x(); }

// the low word of (high, low) >> n, n below 32
FN u32 pair_right(u32 low, u32 high, u32 n) {
    u32 r;
    __asm__("shf.r.wrap.b32 %0,%1,%2,%3;" : "=r"(r) : "r"(low), "r"(high), "r"(n));
    return r;
}
#define SWAP(x) __nvvm_prmt((x), 0, 0x0123) // the four bytes of a word in reverse

// x[0..8] <<= n
#define LEFT(x, n)                                                              \
    do {                                                                        \
        UNROLL for (int q = 7; q > 0; q--) x[q] = pair_right(x[q - 1], x[q], 32 - (n)); \
        x[0] <<= (n);                                                           \
    } while (0)

// ---------------------------------------------------------------- SHA-512

static const CONSTANT u64 K[80] = {
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65, 0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4, 0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec, 0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c, 0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
};

FN u64 turn(u64 x, int n) {
    u32 low = (u32)(n < 32 ? x : x >> 32), high = (u32)(n < 32 ? x >> 32 : x);
    return (u64)pair_right(high, low, n & 31) << 32 | pair_right(low, high, n & 31);
}

FN void sha512_block(u64 *state, u64 *w) {
    u64 s[8];
    UNROLL for (int i = 0; i < 8; i++) s[i] = state[i];
    for (int r = 0;; r += 16) {
        UNROLL for (int i = 0; i < 16; i++) {
            u64 a = s[(0 - i) & 7], b = s[(1 - i) & 7], c = s[(2 - i) & 7], e = s[(4 - i) & 7], f = s[(5 - i) & 7], g = s[(6 - i) & 7];
            u64 t = s[(7 - i) & 7] + (turn(e, 14) ^ turn(e, 18) ^ turn(e, 41)) + ((e & f) ^ (~e & g)) + K[r + i] + w[i];
            s[(3 - i) & 7] += t;
            s[(7 - i) & 7] = t + (turn(a, 28) ^ turn(a, 34) ^ turn(a, 39)) + ((a & b) ^ (a & c) ^ (b & c));
        }
        if (r == 64) break;
        UNROLL for (int i = 0; i < 16; i++) {
            u64 x = w[(i + 1) & 15], y = w[(i + 14) & 15];
            w[i] += (turn(x, 1) ^ turn(x, 8) ^ (x >> 7)) + w[(i + 9) & 15] + (turn(y, 19) ^ turn(y, 61) ^ (y >> 6));
        }
    }
    UNROLL for (int i = 0; i < 8; i++) state[i] += s[i];
}

// eight words from any byte on, lowest byte first
FN void load256(u32 *r, const GLOBAL u32 *bytes, u32 at) {
    const GLOBAL u32 *p = bytes + (at >> 2);
    u32 shift = (at & 3) * 8, last = p[0];
    UNROLL for (int i = 0; i < 8; i++) {
        u32 next = p[i + 1];
        r[i] = pair_right(last, next, shift);
        last = next;
    }
}

// The 64 bytes of the padded message that begin at its byte `from`. `left` bytes of the message are there from this byte on (none or less: it has ended).
FN void load_half(u64 *w, const GLOBAL u32 *bytes, u32 at, i32 left) {
    const GLOBAL u32 *p = bytes + (at >> 2);
    u32 shift = (at & 3) * 8, last = left > 0 ? p[0] : 0;
    UNROLL for (int i = 0; i < 8; i++) {
        i32 n = left - 8 * i;
        u32 one = 0, two = 0;
        if (n > 0) {
            one = p[2 * i + 1], two = p[2 * i + 2];
            w[i] = (u64)SWAP(pair_right(last, one, shift)) << 32 | SWAP(pair_right(one, two, shift));
            last = two;
            if (n < 8) w[i] = (w[i] & ~(~0ull >> (8 * n))) | 0x8000000000000000ull >> (8 * n);
        } else
            w[i] = n == 0 ? 0x8000000000000000ull : 0;
    }
}

// SHA-512(r, a, message) as sixteen words, lowest first
FN void hash(u32 *out, const u32 *r, const u32 *a, const GLOBAL u32 *bytes, u32 at, u32 length) {
    u64 state[8] = {0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179}, w[16];
    UNROLL for (int i = 0; i < 4; i++) {
        w[i] = (u64)SWAP(r[2 * i]) << 32 | SWAP(r[2 * i + 1]);
        w[i + 4] = (u64)SWAP(a[2 * i]) << 32 | SWAP(a[2 * i + 1]);
    }
    u32 blocks = (64 + length + 17 + 127) / 128;
    i32 left = length;
    for (u32 b = 0;; b++) {
        if (b) {
            load_half(w, bytes, at, left);
            at += 64, left -= 64;
        }
        load_half(w + 8, bytes, at, left);
        at += 64, left -= 64;
        if (b == blocks - 1) w[15] = ((u64)length + 64) * 8;
        sha512_block(state, w);
        if (b == blocks - 1) break;
    }
    UNROLL for (int i = 0; i < 8; i++) {
        out[2 * i] = SWAP((u32)(state[i] >> 32));
        out[2 * i + 1] = SWAP((u32)state[i]);
    }
}

// ---------------------------------------------------------------- numbers modulo L = 2^252 + C

#define L_WORDS {0x5cf5d3ed, 0x5812631a, 0xa2f79cd6, 0x14def9de, 0, 0, 0, 0x10000000}
#define L_TWICE {0xb9eba7da, 0xb024c634, 0x45ef39ac, 0x29bdf3bd, 0, 0, 0, 0x20000000}

// r = C * x, x of n words, r of n + 4
FN void times_c(u32 *r, const u32 *x, int n) {
    const u32 c[4] = {0x5cf5d3ed, 0x5812631a, 0xa2f79cd6, 0x14def9de};
    UNROLL for (int i = 0; i < n + 4; i++) r[i] = 0;
    UNROLL for (int j = 0; j < 4; j++) {
        u64 carry = 0;
        UNROLL for (int i = 0; i < n; i++) {
            carry += (u64)c[j] * x[i] + r[i + j];
            r[i + j] = (u32)carry;
            carry >>= 32;
        }
        r[n + j] = (u32)carry;
    }
}

// k = h mod L, the number below L. With 2^252 = -C (mod L), step by step:
//   h = h0 + 2^252 h1,  C h1 = m0 + 2^252 m1,  C m1 = n0 + 2^252 n1:   h = h0 - m0 + n0 - C n1.
// h0, m0, n0 < 2^252 < L and C n1 < L, so that 2L + this lies between 0 and 4L.
FN void reduce(u32 *k, const u32 *h) {
    u32 h1[9], m[13], m1[5], n[9], n1[1], o[5], plus[8], minus[8], t[8];
    const u32 l[8] = L_WORDS, l2[8] = L_TWICE;
    UNROLL for (int i = 0; i < 9; i++) h1[i] = h[7 + i] >> 28 | (i < 8 ? h[8 + i] << 4 : 0);
    times_c(m, h1, 9);
    UNROLL for (int i = 0; i < 5; i++) m1[i] = m[7 + i] >> 28 | m[8 + i] << 4;
    times_c(n, m1, 5);
    n1[0] = n[7] >> 28 | n[8] << 4;
    times_c(o, n1, 1);
    UNROLL for (int i = 0; i < 8; i++) {
        u32 mask = i == 7 ? 0x0fffffff : ~0u;
        plus[i] = h[i] & mask, t[i] = n[i] & mask, minus[i] = m[i] & mask;
    }
    add256(plus, plus, t);
    add256(plus, plus, l2);
    UNROLL for (int i = 0; i < 8; i++) t[i] = i < 5 ? o[i] : 0;
    sub256(plus, plus, minus);
    sub256(plus, plus, t);
    u32 less = sub256(t, plus, l2);
    UNROLL for (int i = 0; i < 8; i++) plus[i] = less ? plus[i] : t[i];
    less = sub256(t, plus, l);
    UNROLL for (int i = 0; i < 8; i++) k[i] = less ? plus[i] : t[i];
}

// ---------------------------------------------------------------- points of -x^2 + y^2 = 1 + d x^2 y^2

static const fe ONE = {{1, 0, 0, 0, 0, 0, 0, 0}};
static const fe D = {{0x135978a3, 0x75eb4dca, 0x4141d8ab, 0x00700a4d, 0x7779e898, 0x8cc74079, 0x2b6ffe73, 0x52036cee}};
static const fe D2 = {{0x26b2f159, 0xebd69b94, 0x8283b156, 0x00e0149a, 0xeef3d130, 0x198e80f2, 0x56dffce7, 0x2406d9dc}};
static const fe ROOT = {{0x4a0ea0b0, 0xc4ee1b27, 0xad2fe478, 0x2f431806, 0x3dfbd7a7, 0x2b4d0099, 0x4fc1df0b, 0x2b832480}}; // its square is -1

typedef struct {
    fe x, y, z, t; // the point (x/z, y/z), and t = xy/z where it is asked for
} point;

// An entry of a table: y + x, y - x, 2 d t, 2 z, eight words each. The table of the base point has z = 1 and leaves 2z out.
#define ENTRY 32
#define BASE_ENTRY 24

// p = 2p
FN void twice(point *p, int want_t) {
    fe a, b, c, e, f, g, h;
    fe_add(&e, &p->x, &p->y);
    fe_sq(&a, &p->x);
    fe_sq(&b, &p->y);
    fe_sq(&c, &p->z);
    fe_sq(&e, &e);
    fe_add(&c, &c, &c);
    fe_add(&h, &a, &b);
    fe_sub(&e, &h, &e);
    fe_sub(&g, &a, &b);
    fe_add(&f, &c, &g);
    fe_mul(&p->x, &e, &f);
    fe_mul(&p->y, &g, &h);
    fe_mul(&p->z, &f, &g);
    if (want_t) fe_mul(&p->t, &e, &h);
}

// p = p + q, or p - q if `minus`. These formulas hold for every two points of the curve, also for equal ones, for the zero and for points of small order.
FN void plus(point *p, const fe *sum, const fe *difference, const fe *dt, const fe *z2, u32 minus, int want_t) {
    fe a, b, c, d, e, f, g, h;
    fe_sub(&a, &p->y, &p->x);
    fe_add(&b, &p->y, &p->x);
    fe_mul(&a, &a, difference); // for -q the caller has exchanged sum and difference
    fe_mul(&b, &b, sum);
    fe_mul(&c, &p->t, dt);
    if (z2)
        fe_mul(&d, &p->z, z2);
    else
        fe_add(&d, &p->z, &p->z);
    fe_sub(&e, &b, &a);
    fe_add(&h, &b, &a);
    fe_sub(&a, &d, &c);
    fe_add(&b, &d, &c);
    UNROLL for (int i = 0; i < 8; i++) {
        f.v[i] = minus ? b.v[i] : a.v[i];
        g.v[i] = minus ? a.v[i] : b.v[i];
    }
    fe_mul(&p->x, &e, &f);
    fe_mul(&p->y, &g, &h);
    fe_mul(&p->z, &f, &g);
    if (want_t) fe_mul(&p->t, &e, &h);
}

FN void plus_entry(point *p, const GLOBAL u32 *q, u32 minus, int has_z, int want_t) {
    fe sum, difference, dt, z2;
    fe_load(&sum, q + (minus ? 8 : 0));
    fe_load(&difference, q + (minus ? 0 : 8));
    fe_load(&dt, q + 16);
    if (has_z) fe_load(&z2, q + 24);
    plus(p, &sum, &difference, &dt, has_z ? &z2 : 0, minus, want_t);
}

// y (below p) belongs to one of the eight points whose order divides 8: 0, 1, -1 and the two of order 8.
FN u32 small_order(const u32 *y) {
    const u32 zero[8] = {0}, one[8] = {1}, minus_one[8] = {0xffffffec, ~0u, ~0u, ~0u, ~0u, ~0u, ~0u, 0x7fffffff},
              eight[8] = {0x8f95e826, 0xb027b2c2, 0x89f4c345, 0xf098eff2, 0x05acdfd5, 0x3933c6d3, 0x880238b1, 0x05fc536d},
              minus_eight[8] = {0x706a17c7, 0x4fd84d3d, 0x760b3cba, 0x0f67100d, 0xfa53202a, 0xc6cc392c, 0x77fdc74e, 0x7a03ac92};
    return same(y, zero) | same(y, one) | same(y, minus_one) | same(y, eight) | same(y, minus_eight);
}

// p = -(the point that `key` encodes); gives 0 if there is none. As in dalek, y may be p or more, and x = 0 with the sign bit set is x = 0.
//   x^2 = u/v with u = y^2 - 1, v = d y^2 + 1; the candidate is x = u v^3 (u v^7)^((p-5)/8), and v x^2 is then u or -u or there is no root.
FN u32 decompress_minus(point *p, const u32 *key) {
    fe u, v, v3, x, y;
    UNROLL for (int i = 0; i < 8; i++) y.v[i] = key[i];
    y.v[7] &= 0x7fffffff;
    fe_sq(&u, &y);
    fe_mul(&v, &u, &D);
    fe_sub(&u, &u, &ONE);
    fe_add(&v, &v, &ONE);
    fe_sq(&v3, &v);
    fe_mul(&v3, &v3, &v);
    fe_sq(&x, &v3);
    fe_mul(&x, &x, &v);
    fe_mul(&x, &x, &u); // u v^7
    fe_root_power(&x, &x);
    fe_mul(&x, &x, &v3);
    fe_mul(&x, &x, &u);
    fe back, sum;
    fe_sq(&back, &x);
    fe_mul(&back, &back, &v);
    fe_add(&sum, &back, &u);
    u32 plain = fe_equal(&back, &u), turned = fe_is_zero(&sum);
    fe other;
    fe_mul(&other, &x, &ROOT);
    UNROLL for (int i = 0; i < 8; i++) x.v[i] = plain ? x.v[i] : other.v[i];
    // the sign bit of the key is the lowest bit of x; here minus x is wanted
    fe low;
    const fe zero = {{0}};
    fe_canon(&low, &x);
    fe_sub(&other, &zero, &low);
    u32 change = (low.v[0] & 1) == key[7] >> 31;
    UNROLL for (int i = 0; i < 8; i++) p->x.v[i] = change ? other.v[i] : low.v[i];
    p->y = y;
    p->z = ONE;
    fe_mul(&p->t, &p->x, &y);
    return plain | turned;
}

// ---------------------------------------------------------------- the check

// S and k in digits: k = sum d_i 32^i with -16 <= d_i < 16 (51 digits), S = sum e_i 2^(15 i) with -2^14 <= e_i < 2^14 (17 digits). With every "minus 16" added
// in front, the digits are just the bits of one number: k + 16 (1 + 32 + 32^2 + ...), and so for S.
#define DIGITS_K {0x21084210, 0x08421084, 0x42108421, 0x10842108, 0x84210842, 0x21084210, 0x08421084, 0x42108421}
#define DIGITS_S {0x20004000, 0x08001000, 0x02000400, 0x00800100, 0x00200040, 0x00080010, 0x00020004, 0x40008001}

// p = [s]B + [k]p for k and s below L; `table` is room for 17 entries. Every thread does the same steps, whatever the numbers are.
FN void walk(point *p, u32 *k, u32 *s, const GLOBAL u32 *base, GLOBAL u32 *table) {
    const u32 digits_k[8] = DIGITS_K, digits_s[8] = DIGITS_S;
    const fe two = {{2}}, zero = {{0}};
    fe sum, difference, dt, z2;
    add256(k, k, digits_k);
    add256(s, s, digits_s);

    // the table: 0 to 16 times p
    fe_store(table, &ONE), fe_store(table + 8, &ONE), fe_store(table + 16, &zero), fe_store(table + 24, &two);
    fe_add(&sum, &p->y, &p->x);
    fe_sub(&difference, &p->y, &p->x);
    fe_mul(&dt, &p->t, &D2);
    GLOBAL u32 *e = table + ENTRY;
    fe_store(e, &sum), fe_store(e + 8, &difference), fe_store(e + 16, &dt), fe_store(e + 24, &two);
    twice(p, 1);
    for (int j = 2;; j++) {
        fe a, b, c, d;
        e += ENTRY;
        fe_add(&a, &p->y, &p->x);
        fe_sub(&b, &p->y, &p->x);
        fe_mul(&c, &p->t, &D2);
        fe_add(&d, &p->z, &p->z);
        fe_store(e, &a), fe_store(e + 8, &b), fe_store(e + 16, &c), fe_store(e + 24, &d);
        if (j == 16) break;
        plus(p, &sum, &difference, &dt, 0, 0, 1);
    }

    // from the top: 5 doublings, a digit of k, and at every third one a digit of s. The first digit of k is the point to begin with.
    LEFT(k, 1);
    LEFT(s, 1);
    i32 d = (i32)(k[7] >> 27) - 16;
    LEFT(k, 5);
    e = table + ENTRY * (d < 0 ? -d : d);
    fe_load(&sum, e + (d < 0 ? 8 : 0));
    fe_load(&difference, e + (d < 0 ? 0 : 8));
    fe_load(&z2, e + 24);
    fe_sub(&p->x, &sum, &difference); // 2x, 2y, 2z
    fe_add(&p->y, &sum, &difference);
    p->z = z2;
    for (int j = 49;; j--) {
        for (int n = 0; n < 5; n++) twice(p, n == 4);
        int both = j % 3 == 0;
        d = (i32)(k[7] >> 27) - 16;
        LEFT(k, 5);
        plus_entry(p, table + ENTRY * (d < 0 ? -d : d), d < 0, 1, both);
        if (both) {
            d = (i32)(s[7] >> 17) - 16384;
            LEFT(s, 15);
            plus_entry(p, base + BASE_ENTRY * (d < 0 ? -d : d), d < 0, 0, 0);
        }
        if (j == 0) break;
    }
}

// rows: place of the signature, of the key and of the message in `bytes`, length of the message.
// tables: 17 entries for each signature. points: x, y, z and R for each signature; z = 0 says that it is not right.
// launch: the number of this launch. It stands behind the last byte (at the next multiple of 4) and behind the last row, and it goes into the first word of R:
// if a copy or a program did not run, what an earlier launch left behind is never taken for an answer.
KERNEL check(const GLOBAL u32 *bytes, u32 size, const GLOBAL u32x4 *rows, u32 count, const GLOBAL u32 *base, GLOBAL u32 *tables, GLOBAL u32 *points, u32 launch) {
    u32 i = me();
    if (i >= count) return;
    u32x4 row = rows[i];
    GLOBAL u32 *out = points + 32 * i;
    u32 r[8], s[8], key[8], k[8], t[8], h[16];
    const u32 l[8] = L_WORDS;
    const fe none = {{0}};
    if (bytes[(size + 3) / 4] != launch || rows[count].x != launch) goto wrong;
    // a row that points outside of the bytes is not right
    if (size < 64 || row.x > size - 64 || row.y > size - 32 || row.w > size || row.z > size - row.w) goto wrong;
    load256(r, bytes, row.x);
    load256(s, bytes, row.x + 32);
    load256(key, bytes, row.y);
    if (!sub256(t, s, l)) goto wrong;
    UNROLL for (int j = 0; j < 8; j++) t[j] = r[j];
    t[7] &= 0x7fffffff;
    if (small_order(t)) goto wrong; // if R is right at all, its y is below p

    point p;
    fe y;
    if (!decompress_minus(&p, key)) goto wrong;
    fe_canon(&y, &p.y);
    if (small_order(y.v)) goto wrong;
    hash(h, r, key, bytes, row.z, row.w);
    reduce(k, h);
    walk(&p, k, s, base, tables + 17 * ENTRY * i);
    if (fe_is_zero(&p.z)) goto wrong; // can not be: no point of the curve has z = 0
    fe_store(out, &p.x);
    fe_store(out + 8, &p.y);
    fe_store(out + 16, &p.z);
    y = (fe){{r[0] ^ launch, r[1], r[2], r[3], r[4], r[5], r[6], r[7]}};
    fe_store(out + 24, &y);
    return;
wrong:
    fe_store(out + 16, &none);
}

// One division for up to SHARE signatures (`stride` apart): 1/(z1 z2 z3 ...) and the products on the way give every 1/z.
#define SHARE 16
// answers: 16 bytes (the number of the launch, how many signatures, 0, 0), then one byte for each signature: 1 = right, 0 = not
KERNEL finish(const GLOBAL u32 *points, u32 count, u32 stride, GLOBAL u8 *answers, u32 launch) {
    u32 first = me();
    if (first == 0) *(GLOBAL u32x4 *)answers = (u32x4){launch, count, 0, 0};
    if (first >= stride || first >= count) return;
    fe before[SHARE], all = ONE;
    int n = 0;
    for (u32 i = first; i < count && n < SHARE; i += stride, n++) {
        fe z;
        fe_load(&z, points + 32 * i + 16);
        before[n] = all;
        if (z.v[0] | z.v[1] | z.v[2] | z.v[3] | z.v[4] | z.v[5] | z.v[6] | z.v[7]) fe_mul(&all, &all, &z);
    }
    fe_invert(&all, &all);
    while (n--) {
        u32 i = first + n * stride, right = 0;
        const GLOBAL u32 *from = points + 32 * i;
        fe x, y, z, r;
        fe_load(&z, from + 16);
        if (z.v[0] | z.v[1] | z.v[2] | z.v[3] | z.v[4] | z.v[5] | z.v[6] | z.v[7]) {
            fe_mul(&r, &all, &before[n]);
            fe_mul(&all, &all, &z);
            fe_load(&x, from);
            fe_load(&y, from + 8);
            fe_mul(&x, &x, &r);
            fe_mul(&y, &y, &r);
            fe_canon(&x, &x);
            fe_canon(&y, &y);
            y.v[7] |= x.v[0] << 31;
            y.v[0] ^= launch;
            fe_load(&r, from + 24);
            right = same(y.v, r.v);
        }
        answers[16 + i] = (u8)right;
    }
}

// The table of the base point: entry i = i B, i = 0 to 2^14, made once when the card is opened.
KERNEL base_table(GLOBAL u32 *base, u32 count) {
    u32 n = me();
    if (n >= count) return;
    const fe sum = {{0xf58c3b85, 0x2fbc93c6, 0xfb8c0e19, 0xcf932dc6, 0x643d42c2, 0x270b4898, 0x33d4ba65, 0x07cf9d3a}},
             difference = {{0xd740913e, 0x9d103905, 0xd140beb3, 0xfd399f05, 0x688f8a09, 0xa5c18434, 0x98f81267, 0x44fd2f92}},
             dt = {{0x877aaa68, 0xabc91205, 0xccaac49e, 0x26d9e823, 0xdd43598c, 0x5a1b7dcb, 0x9f0c65a8, 0x6f117b68}};
    point p = {{{0}}, {{1}}, {{1}}, {{0}}};
    for (int j = 14; j >= 0; j--) {
        twice(&p, 1);
        if (n >> j & 1) plus(&p, &sum, &difference, &dt, 0, 0, 1);
    }
    fe z, x, y, a;
    fe_invert(&z, &p.z);
    fe_mul(&x, &p.x, &z);
    fe_mul(&y, &p.y, &z);
    GLOBAL u32 *e = base + BASE_ENTRY * n;
    fe_add(&a, &y, &x);
    fe_canon(&a, &a);
    fe_store(e, &a);
    fe_sub(&a, &y, &x);
    fe_canon(&a, &a);
    fe_store(e + 8, &a);
    fe_mul(&a, &x, &y);
    fe_mul(&a, &a, &D2);
    fe_canon(&a, &a);
    fe_store(e + 16, &a);
}
