// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// Runs the parts of kernel.c alone, so that a test can compare each with big numbers on the processor. Not part of the crate's program.

#include "kernel.c"

// in: 16 words for each thread, out: 8 words
KERNEL probe(const GLOBAL u32 *in, GLOBAL u32 *out, u32 count, u32 what) {
    u32 n = me();
    if (n >= count) return;
    fe a, b, r = {{0}};
    u32 all[16], k[8];
    fe_load(&a, in + 16 * n);
    fe_load(&b, in + 16 * n + 8);
    UNROLL for (int i = 0; i < 8; i++) all[i] = a.v[i], all[i + 8] = b.v[i];
    if (what == 0) fe_mul(&r, &a, &b);
    if (what == 1) fe_sq(&r, &a);
    if (what == 2) fe_add(&r, &a, &b);
    if (what == 3) fe_sub(&r, &a, &b);
    if (what == 4) fe_canon(&r, &a);
    if (what == 5) fe_invert(&r, &a);
    if (what == 6) fe_root_power(&r, &a);
    if (what == 7) {
        reduce(k, all);
        UNROLL for (int i = 0; i < 8; i++) r.v[i] = k[i];
    }
    if (what == 8) r.v[0] = fe_equal(&a, &b);
    if (what == 9) r.v[0] = small_order(a.v);
    if (what == 10) {
        point p;
        r.v[0] = decompress_minus(&p, a.v);
        if (r.v[0]) fe_canon(&r, &p.x);
    }
    if (what == 11) r.v[0] = sub256(k, a.v, b.v);
    fe_store(out + 8 * n, &r);
}

// SHA-512 of the message of each row (its first 64 bytes stand where R and A stand), 16 words
KERNEL probe_hash(const GLOBAL u32 *bytes, const GLOBAL u32x4 *rows, GLOBAL u32 *out, u32 count) {
    u32 n = me(), r[8], a[8], h[16];
    if (n >= count) return;
    load256(r, bytes, rows[n].x);
    load256(a, bytes, rows[n].y);
    hash(h, r, a, bytes, rows[n].z, rows[n].w);
    UNROLL for (int i = 0; i < 16; i++) out[16 * n + i] = h[i];
}

// in: a key, k and s for each thread, 24 words, k and s below L. out: the encoding of [s]B - [k]A, or ones if the key is none.
KERNEL probe_walk(const GLOBAL u32 *in, const GLOBAL u32 *base, GLOBAL u32 *tables, GLOBAL u32 *out, u32 count) {
    u32 n = me(), key[8], k[8], s[8];
    if (n >= count) return;
    load256(key, in, 96 * n);
    load256(k, in, 96 * n + 32);
    load256(s, in, 96 * n + 64);
    point p;
    fe z, x, y = {{~0u, ~0u, ~0u, ~0u, ~0u, ~0u, ~0u, ~0u}};
    if (decompress_minus(&p, key)) {
        walk(&p, k, s, base, tables + 17 * ENTRY * n);
        fe_invert(&z, &p.z);
        fe_mul(&x, &p.x, &z);
        fe_mul(&y, &p.y, &z);
        fe_canon(&x, &x);
        fe_canon(&y, &y);
        y.v[7] |= x.v[0] << 31;
    }
    fe_store(out + 8 * n, &y);
}

// how many multiplications (what = 0) or squares (1) the card does: `turns` times 8 for each thread
KERNEL probe_speed(GLOBAL u32 *out, u32 count, u32 turns, u32 what) {
    u32 n = me();
    if (n >= count) return;
    fe a = {{n, 1, 2, 3, 4, 5, 6, 7}}, b = {{n, 7, 6, 5, 4, 3, 2, 1}};
    if (what == 0) {
        for (u32 i = 0; i < turns; i++) { UNROLL for (int j = 0; j < 4; j++) fe_mul(&a, &a, &b), fe_mul(&b, &b, &a); }
    } else if (what == 1) {
        for (u32 i = 0; i < turns; i++) { UNROLL for (int j = 0; j < 8; j++) fe_sq(&a, &a); }
    } else if (what == 2) {
        for (u32 i = 0; i < turns; i++) { UNROLL for (int j = 0; j < 4; j++) fe_add(&a, &a, &b), fe_add(&b, &b, &a); }
    } else {
        for (u32 i = 0; i < turns; i++) { UNROLL for (int j = 0; j < 4; j++) fe_sub(&a, &a, &b), fe_sub(&b, &b, &a); }
    }
    fe_add(&a, &a, &b);
    fe_store(out + 8 * n, &a);
}
