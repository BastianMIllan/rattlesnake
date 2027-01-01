// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

// The program of the tests. Its instruction data says what it does, see `ops` in ../src/robot.rs. build.sh makes the two files *.so.
typedef unsigned char u8;
typedef unsigned int u32;
typedef unsigned long long u64;

typedef struct { const u8 *key; u64 *lamports; u64 data_len; u8 *data; const u8 *owner; u64 rent_epoch; u8 is_signer, is_writable, executable; } Info;
typedef struct { const u8 *key; u8 is_writable, is_signer; } Meta;
typedef struct { const u8 *program; const Meta *accounts; u64 accounts_len; const u8 *data; u64 data_len; } Ix;

#ifdef V3
// system calls have the hash of their name as number
#define CALL(ret, name, hash, args) static ret (*const name) args = (ret (*) args) hash##ULL
#else
#define CALL(ret, name, hash, args) extern ret name args
#endif
#include "calls.h"

// registers at the start, before anything else has run
typedef struct { u8 *in; const u8 *data; u64 r3, r4, r5; u64 parsed; } Start;

#define HEAP 0x300000000ULL
#define INFOS ((Info *)HEAP)
#define METAS ((Meta *)(HEAP + 16384))
#define UPPER_HEAP ((volatile u64 *)(HEAP + 24576))
// a frame far above those that this program uses; it belongs to the stack with gaps and without
#define UPPER_STACK ((volatile u64 *)(0x200000000ULL + 40 * 4096))

// the compiler calls it for copies of whole structures
void *memcpy(void *to, const void *from, u64 n) {
    for (u64 i = 0; i < n / 8; i++) ((volatile u64 *)to)[i] = ((const u64 *)from)[i];
    return to;
}

static __attribute__((noinline)) void parse(Start *s) {
    if (s->parsed) return;
    s->parsed = 1;
    u64 n = *(u64 *)s->in;
    u8 *p = s->in + 8;
    for (u64 i = 0; i < n; i++) {
        Info *a = INFOS + i;
        if (*p != 0xff) {
            *a = INFOS[*p];
            p += 8;
            continue;
        }
        a->is_signer = p[1];
        a->is_writable = p[2];
        a->executable = p[3];
        a->key = p + 8;
        a->owner = p + 40;
        a->lamports = (u64 *)(p + 72);
        a->data_len = *(u64 *)(p + 80);
        a->data = p + 88;
        p += 88 + a->data_len + 10240;
        p = (u8 *)(((u64)p + 7) & ~7ULL);
        a->rent_epoch = *(u64 *)p;
        p += 8;
    }
}

static __attribute__((noinline)) u64 call(Start *s, const u8 *d, u64 n) {
    parse(s);
    u64 target = d[0], metas = d[1];
    for (u64 i = 0; i < metas; i++) {
        METAS[i].key = INFOS[d[2 + 2 * i]].key;
        METAS[i].is_writable = d[3 + 2 * i] & 1;
        METAS[i].is_signer = d[3 + 2 * i] >> 1 & 1;
    }
    Ix ix = {INFOS[target].key, METAS, metas, d + 2 + 2 * metas, n - 2 - 2 * metas};
    return sol_invoke_signed_c(&ix, INFOS, *(u64 *)s->in, 0, 0);
}

// are r3, r4 and r5 what the input region says
static __attribute__((noinline)) u64 slice(Start *s) {
    if (s->r3 != *(u64 *)(s->data - 8)) return 101;
    if (s->r5 != *(u64 *)s->in) return 102;
    if (s->r4 == 0) return 103;
    u8 *p = s->in + 8;
    for (u64 i = 0; i < s->r5; i++) {
        u8 *is = ((u8 **)s->r4)[i];
        sol_log_64_(i, (u64)is, (u64)p, *is, *p);
        if (*p != 0xff) {
            p += 8;
        } else {
            p += 88 + *(u64 *)(p + 80) + 10240;
            p = (u8 *)(((u64)p + 7) & ~7ULL) + 8;
        }
    }
    return 0;
}

// in memory, not in the code: the format of SBPFv3 wants a part with constants
static const volatile u64 DIRT[2] = {0xaaaaaaaaaaaaaaaaULL, 0xbbbbbbbbbbbbbbbbULL};

// everything a run gets has to be zero, however deep it is; and it leaves something behind for the next one
static __attribute__((noinline)) u64 zero(void) {
    u64 bad = 0;
    for (u64 i = 0; i < 128; i++) {
        if (UPPER_STACK[i]) bad |= 1;
        if (UPPER_HEAP[i]) bad |= 2;
        UPPER_STACK[i] = DIRT[0];
        UPPER_HEAP[i] = DIRT[1];
    }
    return bad ? 200 + bad : 0;
}

static __attribute__((noinline)) u64 run(Start *s, const u8 *d, u64 n) {
    if (n == 0) return 0;
    u8 op = *d++;
    n--;
    switch (op) {
    case 1: return call(s, d, n);
    case 2: return slice(s);
    case 3: sol_log_64_(sol_get_stack_height(), 0, 0, 0, 0); return 0;
    case 4: parse(s); INFOS[d[0]].data[d[1]] = d[2]; return 0;
    case 5: return d[0];
    case 6: return zero();
    case 7: {
        for (u64 i = 0; i < d[0]; i++) {
            u64 r = run(s, d + 1, n - 1);
            if (r) return r;
        }
        return 0;
    }
    case 8: {
        u64 first = d[0] | (u64)d[1] << 8;
        u64 r = run(s, d + 2, first);
        if (r) return r;
        return run(s, d + 2 + first, n - 2 - first);
    }
    case 9: {
        volatile u64 *at = (volatile u64 *)s->r4 + d[0];
        *at = 0x1234;
        sol_log_64_(*at, 0, 0, 0, 0);
        return 0;
    }
    case 10: {
        for (volatile u64 i = 0; i < d[0]; i++) {}
        return 0;
    }
    case 11: sol_set_return_data(d, n); return 0;
    case 12: sol_log_compute_units_(); return 0;
    case 13: {
        // reads behind the end of the slice
        volatile u8 *at = ((volatile u8 **)s->r4)[s->r5 + d[0]];
        sol_log_64_((u64)at, 0, 0, 0, 0);
        return 0;
    }
    }
    return 255;
}

u64 entrypoint(u8 *in, const u8 *data, u64 r3, u64 r4, u64 r5) {
    u64 n = *(u64 *)(data - 8);
    if (n == 0 || data[0] == 0) {
        // nothing but the registers; the old loader v1 gets this far, too
        sol_log_64_((u64)in, (u64)data, r3, r4, r5);
        u64 all[5] = {(u64)in, (u64)data, r3, r4, r5};
        sol_set_return_data((u8 *)all, 40);
        return 0;
    }
    Start s = {in, data, r3, r4, r5, 0};
    return run(&s, data, n);
}
