// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// Numbers modulo p = 2^255 - 19 on a graphics card: eight words of 32 bits, lowest first. Every function takes ANY value below 2^256 and gives some value
// below 2^256 that is the same modulo p; only `fe_canon` gives the one value below p. No bound has to be kept in mind by the caller.
// 2^256 = 38 (mod p), so whatever leaves the eighth word comes back 38 times at the bottom.

typedef unsigned char u8;
typedef unsigned int u32;
typedef int i32;
typedef unsigned long long u64;
typedef u32 u32x4 __attribute__((ext_vector_type(4)));

#define GLOBAL __attribute__((address_space(1)))
#define CONSTANT __attribute__((address_space(4)))
#define FN static inline __attribute__((always_inline))
#define KERNEL __attribute__((nvptx_kernel)) void
#define UNROLL _Pragma("clang loop unroll(full)")

typedef struct {
    u32 v[8];
} fe;

#define OUT8(r) [r0] "=&r"((r)->v[0]), [r1] "=&r"((r)->v[1]), [r2] "=&r"((r)->v[2]), [r3] "=&r"((r)->v[3]), [r4] "=&r"((r)->v[4]), [r5] "=&r"((r)->v[5]), [r6] "=&r"((r)->v[6]), [r7] "=&r"((r)->v[7])
#define INA(a) [a0] "r"((a)->v[0]), [a1] "r"((a)->v[1]), [a2] "r"((a)->v[2]), [a3] "r"((a)->v[3]), [a4] "r"((a)->v[4]), [a5] "r"((a)->v[5]), [a6] "r"((a)->v[6]), [a7] "r"((a)->v[7])
#define INB(b) [b0] "r"((b)->v[0]), [b1] "r"((b)->v[1]), [b2] "r"((b)->v[2]), [b3] "r"((b)->v[3]), [b4] "r"((b)->v[4]), [b5] "r"((b)->v[5]), [b6] "r"((b)->v[6]), [b7] "r"((b)->v[7])
#define A(i) "%[a" #i "]"
#define B(i) "%[b" #i "]"

// One product of 64 bits each, (h, l) = x * y + ... ; the compiler of the driver makes one instruction out of each pair.
#define PRODUCT(l, h, x, y) "mul.lo.u32 " #l "," x "," y ";mul.hi.u32 " #h "," x "," y ";\n"                          // no carry, no sum
#define FIRST(l, h, x, y) "mad.lo.cc.u32 " #l "," x "," y "," #l ";madc.hi.cc.u32 " #h "," x "," y "," #h ";\n"       // a chain begins
#define NEXT(l, h, x, y) "madc.lo.cc.u32 " #l "," x "," y "," #l ";madc.hi.cc.u32 " #h "," x "," y "," #h ";\n"       // carry in and out
#define LAST(l, h, x, y) "madc.lo.cc.u32 " #l "," x "," y "," #l ";madc.hi.u32 " #h "," x "," y ",0;\n"               // h is new: no carry can leave it
#define LAST_NEW(l, h, x, y) "madc.lo.cc.u32 " #l "," x "," y ",0;madc.hi.u32 " #h "," x "," y ",0;\n"                // l and h are new
#define ALONE(l, h, x, y) "mad.lo.cc.u32 " #l "," x "," y "," #l ";madc.hi.u32 " #h "," x "," y ",0;\n"               // a chain of one, h is new
#define CARRY(l) "addc.u32 " #l ",0,0;\n"

// e0..e15 (512 bits) -> r0..r7: e_low + 38 e_high, the ninth word t8 <= 38 once more, and the last carry a third time (what is left then is below 1,444).
#define FOLD                                                                                                                                               \
    FIRST(e0, e1, "e8", "38") NEXT(e2, e3, "e10", "38") NEXT(e4, e5, "e12", "38") NEXT(e6, e7, "e14", "38") CARRY(t8)                                      \
    PRODUCT(t0, t1, "e9", "38") PRODUCT(t2, t3, "e11", "38") PRODUCT(t4, t5, "e13", "38") PRODUCT(t6, t7, "e15", "38")                                     \
    "add.cc.u32 e1,e1,t0;addc.cc.u32 e2,e2,t1;addc.cc.u32 e3,e3,t2;addc.cc.u32 e4,e4,t3;\n"                                                                \
    "addc.cc.u32 e5,e5,t4;addc.cc.u32 e6,e6,t5;addc.cc.u32 e7,e7,t6;addc.u32 t8,t8,t7;\n"                                                                  \
    "mul.lo.u32 t8,t8,38;\n"                                                                                                                               \
    "add.cc.u32 %[r0],e0,t8;addc.cc.u32 %[r1],e1,0;addc.cc.u32 %[r2],e2,0;addc.cc.u32 %[r3],e3,0;\n"                                                       \
    "addc.cc.u32 %[r4],e4,0;addc.cc.u32 %[r5],e5,0;addc.cc.u32 %[r6],e6,0;addc.cc.u32 %[r7],e7,0;addc.u32 t8,0,0;\n"                                       \
    "mad.lo.u32 %[r0],t8,38,%[r0];\n"

// Products of even weight are collected in e, those of odd weight in o (o0 has the weight 1), so that a row is two chains without overlap.
FN void fe_mul(fe *r, const fe *a, const fe *b) {
    __asm__("{\n.reg .u32 e<16>;\n.reg .u32 o<15>;\n.reg .u32 t<9>;\n"
        PRODUCT(e0, e1, A(0), B(0)) PRODUCT(e2, e3, A(2), B(0)) PRODUCT(e4, e5, A(4), B(0)) PRODUCT(e6, e7, A(6), B(0))
        PRODUCT(o0, o1, A(1), B(0)) PRODUCT(o2, o3, A(3), B(0)) PRODUCT(o4, o5, A(5), B(0)) PRODUCT(o6, o7, A(7), B(0))
        FIRST(o0, o1, A(0), B(1)) NEXT(o2, o3, A(2), B(1)) NEXT(o4, o5, A(4), B(1)) NEXT(o6, o7, A(6), B(1)) CARRY(o8)
        FIRST(e2, e3, A(1), B(1)) NEXT(e4, e5, A(3), B(1)) NEXT(e6, e7, A(5), B(1)) LAST_NEW(e8, e9, A(7), B(1))
        FIRST(e2, e3, A(0), B(2)) NEXT(e4, e5, A(2), B(2)) NEXT(e6, e7, A(4), B(2)) NEXT(e8, e9, A(6), B(2)) CARRY(e10)
        FIRST(o2, o3, A(1), B(2)) NEXT(o4, o5, A(3), B(2)) NEXT(o6, o7, A(5), B(2)) LAST(o8, o9, A(7), B(2))
        FIRST(o2, o3, A(0), B(3)) NEXT(o4, o5, A(2), B(3)) NEXT(o6, o7, A(4), B(3)) NEXT(o8, o9, A(6), B(3)) CARRY(o10)
        FIRST(e4, e5, A(1), B(3)) NEXT(e6, e7, A(3), B(3)) NEXT(e8, e9, A(5), B(3)) LAST(e10, e11, A(7), B(3))
        FIRST(e4, e5, A(0), B(4)) NEXT(e6, e7, A(2), B(4)) NEXT(e8, e9, A(4), B(4)) NEXT(e10, e11, A(6), B(4)) CARRY(e12)
        FIRST(o4, o5, A(1), B(4)) NEXT(o6, o7, A(3), B(4)) NEXT(o8, o9, A(5), B(4)) LAST(o10, o11, A(7), B(4))
        FIRST(o4, o5, A(0), B(5)) NEXT(o6, o7, A(2), B(5)) NEXT(o8, o9, A(4), B(5)) NEXT(o10, o11, A(6), B(5)) CARRY(o12)
        FIRST(e6, e7, A(1), B(5)) NEXT(e8, e9, A(3), B(5)) NEXT(e10, e11, A(5), B(5)) LAST(e12, e13, A(7), B(5))
        FIRST(e6, e7, A(0), B(6)) NEXT(e8, e9, A(2), B(6)) NEXT(e10, e11, A(4), B(6)) NEXT(e12, e13, A(6), B(6)) CARRY(e14)
        FIRST(o6, o7, A(1), B(6)) NEXT(o8, o9, A(3), B(6)) NEXT(o10, o11, A(5), B(6)) LAST(o12, o13, A(7), B(6))
        FIRST(o6, o7, A(0), B(7)) NEXT(o8, o9, A(2), B(7)) NEXT(o10, o11, A(4), B(7)) NEXT(o12, o13, A(6), B(7)) CARRY(o14)
        FIRST(e8, e9, A(1), B(7)) NEXT(e10, e11, A(3), B(7)) NEXT(e12, e13, A(5), B(7)) LAST(e14, e15, A(7), B(7))
        "add.cc.u32 e1,e1,o0;addc.cc.u32 e2,e2,o1;addc.cc.u32 e3,e3,o2;addc.cc.u32 e4,e4,o3;addc.cc.u32 e5,e5,o4;\n"
        "addc.cc.u32 e6,e6,o5;addc.cc.u32 e7,e7,o6;addc.cc.u32 e8,e8,o7;addc.cc.u32 e9,e9,o8;addc.cc.u32 e10,e10,o9;\n"
        "addc.cc.u32 e11,e11,o10;addc.cc.u32 e12,e12,o11;addc.cc.u32 e13,e13,o12;addc.cc.u32 e14,e14,o13;addc.u32 e15,e15,o14;\n"
        FOLD "}" : OUT8(r) : INA(a), INB(b));
}

// The 28 products of different words once, all of it twice, and the 8 squares.
FN void fe_sq(fe *r, const fe *a) {
    __asm__("{\n.reg .u32 e<16>;\n.reg .u32 o<15>;\n.reg .u32 t<9>;\n"
        PRODUCT(o0, o1, A(0), A(1)) PRODUCT(o2, o3, A(0), A(3)) PRODUCT(o4, o5, A(0), A(5)) PRODUCT(o6, o7, A(0), A(7))
        PRODUCT(e2, e3, A(0), A(2)) PRODUCT(e4, e5, A(0), A(4)) PRODUCT(e6, e7, A(0), A(6))
        FIRST(o2, o3, A(1), A(2)) NEXT(o4, o5, A(1), A(4)) NEXT(o6, o7, A(1), A(6)) CARRY(o8)
        FIRST(e4, e5, A(1), A(3)) NEXT(e6, e7, A(1), A(5)) LAST_NEW(e8, e9, A(1), A(7))
        FIRST(o4, o5, A(2), A(3)) NEXT(o6, o7, A(2), A(5)) LAST(o8, o9, A(2), A(7))
        FIRST(e6, e7, A(2), A(4)) NEXT(e8, e9, A(2), A(6)) CARRY(e10)
        FIRST(o6, o7, A(3), A(4)) NEXT(o8, o9, A(3), A(6)) CARRY(o10)
        FIRST(e8, e9, A(3), A(5)) LAST(e10, e11, A(3), A(7))
        FIRST(o8, o9, A(4), A(5)) LAST(o10, o11, A(4), A(7))
        FIRST(e10, e11, A(4), A(6)) CARRY(e12)
        FIRST(o10, o11, A(5), A(6)) CARRY(o12)
        ALONE(e12, e13, A(5), A(7))
        ALONE(o12, o13, A(6), A(7))
        "add.cc.u32 e2,e2,o1;addc.cc.u32 e3,e3,o2;addc.cc.u32 e4,e4,o3;addc.cc.u32 e5,e5,o4;addc.cc.u32 e6,e6,o5;addc.cc.u32 e7,e7,o6;\n"
        "addc.cc.u32 e8,e8,o7;addc.cc.u32 e9,e9,o8;addc.cc.u32 e10,e10,o9;addc.cc.u32 e11,e11,o10;addc.cc.u32 e12,e12,o11;addc.cc.u32 e13,e13,o12;addc.u32 e14,o13,0;\n"
        "add.cc.u32 e1,o0,o0;addc.cc.u32 e2,e2,e2;addc.cc.u32 e3,e3,e3;addc.cc.u32 e4,e4,e4;addc.cc.u32 e5,e5,e5;addc.cc.u32 e6,e6,e6;addc.cc.u32 e7,e7,e7;\n"
        "addc.cc.u32 e8,e8,e8;addc.cc.u32 e9,e9,e9;addc.cc.u32 e10,e10,e10;addc.cc.u32 e11,e11,e11;addc.cc.u32 e12,e12,e12;addc.cc.u32 e13,e13,e13;\n"
        "addc.cc.u32 e14,e14,e14;addc.u32 e15,0,0;mov.u32 e0,0;\n"
        FIRST(e0, e1, A(0), A(0)) NEXT(e2, e3, A(1), A(1)) NEXT(e4, e5, A(2), A(2)) NEXT(e6, e7, A(3), A(3))
        NEXT(e8, e9, A(4), A(4)) NEXT(e10, e11, A(5), A(5)) NEXT(e12, e13, A(6), A(6)) NEXT(e14, e15, A(7), A(7))
        FOLD "}" : OUT8(r) : INA(a));
}

FN void fe_add(fe *r, const fe *a, const fe *b) {
    __asm__("{\n.reg .u32 c;\n"
        "add.cc.u32 %[r0]," A(0) "," B(0) ";addc.cc.u32 %[r1]," A(1) "," B(1) ";addc.cc.u32 %[r2]," A(2) "," B(2) ";addc.cc.u32 %[r3]," A(3) "," B(3) ";\n"
        "addc.cc.u32 %[r4]," A(4) "," B(4) ";addc.cc.u32 %[r5]," A(5) "," B(5) ";addc.cc.u32 %[r6]," A(6) "," B(6) ";addc.cc.u32 %[r7]," A(7) "," B(7) ";\n"
        "addc.u32 c,0,0;mul.lo.u32 c,c,38;\n"
        "add.cc.u32 %[r0],%[r0],c;addc.cc.u32 %[r1],%[r1],0;addc.cc.u32 %[r2],%[r2],0;addc.cc.u32 %[r3],%[r3],0;\n"
        "addc.cc.u32 %[r4],%[r4],0;addc.cc.u32 %[r5],%[r5],0;addc.cc.u32 %[r6],%[r6],0;addc.cc.u32 %[r7],%[r7],0;\n"
        // a second carry leaves less than 38 behind: the lowest word takes 38 more without a carry
        "addc.u32 c,0,0;mad.lo.u32 %[r0],c,38,%[r0];\n}" : OUT8(r) : INA(a), INB(b));
}

FN void fe_sub(fe *r, const fe *a, const fe *b) {
    __asm__("{\n.reg .u32 c;\n"
        "sub.cc.u32 %[r0]," A(0) "," B(0) ";subc.cc.u32 %[r1]," A(1) "," B(1) ";subc.cc.u32 %[r2]," A(2) "," B(2) ";subc.cc.u32 %[r3]," A(3) "," B(3) ";\n"
        "subc.cc.u32 %[r4]," A(4) "," B(4) ";subc.cc.u32 %[r5]," A(5) "," B(5) ";subc.cc.u32 %[r6]," A(6) "," B(6) ";subc.cc.u32 %[r7]," A(7) "," B(7) ";\n"
        "subc.u32 c,0,0;and.b32 c,c,38;\n"
        "sub.cc.u32 %[r0],%[r0],c;subc.cc.u32 %[r1],%[r1],0;subc.cc.u32 %[r2],%[r2],0;subc.cc.u32 %[r3],%[r3],0;\n"
        "subc.cc.u32 %[r4],%[r4],0;subc.cc.u32 %[r5],%[r5],0;subc.cc.u32 %[r6],%[r6],0;subc.cc.u32 %[r7],%[r7],0;\n"
        // a second borrow leaves at least 2^256 - 37 behind: the lowest word gives 38 more without a borrow
        "subc.u32 c,0,0;and.b32 c,c,38;sub.u32 %[r0],%[r0],c;\n}" : OUT8(r) : INA(a), INB(b));
}

// r = a + b as numbers of 256 bits, gives the carry
FN u32 add256(u32 *r, const u32 *a, const u32 *b) {
    u32 c;
    __asm__("add.cc.u32 %0,%9,%17;addc.cc.u32 %1,%10,%18;addc.cc.u32 %2,%11,%19;addc.cc.u32 %3,%12,%20;\n"
        "addc.cc.u32 %4,%13,%21;addc.cc.u32 %5,%14,%22;addc.cc.u32 %6,%15,%23;addc.cc.u32 %7,%16,%24;addc.u32 %8,0,0;"
        : "=&r"(r[0]), "=&r"(r[1]), "=&r"(r[2]), "=&r"(r[3]), "=&r"(r[4]), "=&r"(r[5]), "=&r"(r[6]), "=&r"(r[7]), "=&r"(c)
        : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]), "r"(a[4]), "r"(a[5]), "r"(a[6]), "r"(a[7]),
          "r"(b[0]), "r"(b[1]), "r"(b[2]), "r"(b[3]), "r"(b[4]), "r"(b[5]), "r"(b[6]), "r"(b[7]));
    return c;
}

// r = a - b as numbers of 256 bits, gives 1 if a < b
FN u32 sub256(u32 *r, const u32 *a, const u32 *b) {
    u32 c;
    __asm__("sub.cc.u32 %0,%9,%17;subc.cc.u32 %1,%10,%18;subc.cc.u32 %2,%11,%19;subc.cc.u32 %3,%12,%20;\n"
        "subc.cc.u32 %4,%13,%21;subc.cc.u32 %5,%14,%22;subc.cc.u32 %6,%15,%23;subc.cc.u32 %7,%16,%24;subc.u32 %8,0,0;"
        : "=&r"(r[0]), "=&r"(r[1]), "=&r"(r[2]), "=&r"(r[3]), "=&r"(r[4]), "=&r"(r[5]), "=&r"(r[6]), "=&r"(r[7]), "=&r"(c)
        : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]), "r"(a[4]), "r"(a[5]), "r"(a[6]), "r"(a[7]),
          "r"(b[0]), "r"(b[1]), "r"(b[2]), "r"(b[3]), "r"(b[4]), "r"(b[5]), "r"(b[6]), "r"(b[7]));
    return c & 1;
}

// The one value below p. a = 2^255 h + l (h is 0 or 1) becomes l + 19 h < 2^255 + 19 = p + 38, and then p goes off once if it can:
// x >= p exactly if x + 19 reaches 2^255, and x + 19 - 2^255 is x - p.
FN void fe_canon(fe *r, const fe *a) {
    u32 low[8], more[8], nineteen[8] = {19, 0, 0, 0, 0, 0, 0, 0}, h[8] = {(a->v[7] >> 31) * 19, 0, 0, 0, 0, 0, 0, 0};
    UNROLL for (int i = 0; i < 8; i++) low[i] = a->v[i];
    low[7] &= 0x7fffffff;
    add256(low, low, h);
    add256(more, low, nineteen);
    u32 off = more[7] >> 31;
    UNROLL for (int i = 0; i < 8; i++) r->v[i] = off ? more[i] : low[i];
    r->v[7] &= 0x7fffffff;
}

FN u32 same(const u32 *a, const u32 *b) {
    u32 d = 0;
    UNROLL for (int i = 0; i < 8; i++) d |= a[i] ^ b[i];
    return d == 0;
}

FN u32 fe_is_zero(const fe *a) {
    fe c;
    fe_canon(&c, a);
    return (c.v[0] | c.v[1] | c.v[2] | c.v[3] | c.v[4] | c.v[5] | c.v[6] | c.v[7]) == 0;
}

// the same number modulo p
FN u32 fe_equal(const fe *a, const fe *b) {
    fe d;
    fe_sub(&d, a, b);
    return fe_is_zero(&d);
}

// a^(2^n), n > 0
FN void fe_square_times(fe *r, const fe *a, int n) {
    fe x = *a;
    do fe_sq(&x, &x);
    while (--n);
    *r = x;
}

// z^(2^250 - 1) and z^11
FN void fe_long_power(fe *r, fe *z11, const fe *z) {
    fe z2, z9, a, b, c, d;
    fe_sq(&z2, z);
    fe_square_times(&a, &z2, 2);
    fe_mul(&z9, z, &a);
    fe_mul(z11, &z2, &z9);
    fe_sq(&a, z11);
    fe_mul(&a, &z9, &a); // 2^5 - 1
    fe_square_times(&b, &a, 5);
    fe_mul(&b, &b, &a); // 2^10 - 1
    fe_square_times(&c, &b, 10);
    fe_mul(&c, &c, &b); // 2^20 - 1
    fe_square_times(&d, &c, 20);
    fe_mul(&d, &d, &c); // 2^40 - 1
    fe_square_times(&d, &d, 10);
    fe_mul(&b, &d, &b); // 2^50 - 1
    fe_square_times(&c, &b, 50);
    fe_mul(&c, &c, &b); // 2^100 - 1
    fe_square_times(&d, &c, 100);
    fe_mul(&d, &d, &c); // 2^200 - 1
    fe_square_times(&d, &d, 50);
    fe_mul(r, &d, &b); // 2^250 - 1
}

// 1/z = z^(p - 2) = z^(2^255 - 21); 0 stays 0
FN void fe_invert(fe *r, const fe *z) {
    fe a, z11;
    fe_long_power(&a, &z11, z);
    fe_square_times(&a, &a, 5);
    fe_mul(r, &a, &z11);
}

// z^((p - 5) / 8) = z^(2^252 - 3)
FN void fe_root_power(fe *r, const fe *z) {
    fe a, z11;
    fe_long_power(&a, &z11, z);
    fe_square_times(&a, &a, 2);
    fe_mul(r, &a, z);
}

FN void fe_load(fe *r, const GLOBAL u32 *p) {
    u32x4 a = *(const GLOBAL u32x4 *)p, b = *(const GLOBAL u32x4 *)(p + 4);
    r->v[0] = a.x, r->v[1] = a.y, r->v[2] = a.z, r->v[3] = a.w, r->v[4] = b.x, r->v[5] = b.y, r->v[6] = b.z, r->v[7] = b.w;
}

FN void fe_store(GLOBAL u32 *p, const fe *a) {
    *(GLOBAL u32x4 *)p = (u32x4){a->v[0], a->v[1], a->v[2], a->v[3]};
    *(GLOBAL u32x4 *)(p + 4) = (u32x4){a->v[4], a->v[5], a->v[6], a->v[7]};
}
