//! Field arithmetic mod p = 2^255 - 19, eight (or four) independent elements per vector.
//!
//! Representation: radix 2^51, five unsigned 64-bit limbs per lane, value = sum l[k] 2^(51k) (mod p).
//! Limbs are kept in classes by their largest possible value (all bounds are strict):
//!   M  ("multiplier input")  every limb < 2^52. vpmadd52 reads only bits 0..51 of each input,
//!                            so every input of mul/sq MUST be in class M.
//!   C  (output of `carry`)   limb 0 < 2^51 + 2^18, limbs 1..4 < 2^51 + 2^13   (C is a subset of M,
//!                            and every C limb is <= 2^52 - 38, so 2p - C is in M: see `neg`)
//!   U  (output of mul_u/sq_u) every limb < 267*2^52 < 2^60.06 (see mul_u); 1024p limbwise exceeds it
//!   F  (output of `canon`)   every limb < 2^51 and the value is the canonical residue in [0, p)
//! Carry accepts any limbs < 2^64 and returns class C with limb 0 < 2^51 + 2^18, limbs 1..4 < 2^51 + 2^13.
//! Every function states the class it needs and the class it returns; the point formulas in `pt`
//! argue each use (sums of classes are summed bound by bound and must stay below 2^63 before `carry`).
#![allow(clippy::missing_safety_doc)]
use crate::simd::Simd;

pub const M51: u64 = (1u64 << 51) - 1;
/// limbs of p, 2p and 32p
pub const P: [u64; 5] = [M51 - 18, M51, M51, M51, M51];
const P2: [u64; 5] = [2 * (M51 - 18), 2 * M51, 2 * M51, 2 * M51, 2 * M51];
const P32: [u64; 5] = [32 * (M51 - 18), 32 * M51, 32 * M51, 32 * M51, 32 * M51];

#[derive(Clone, Copy)]
pub struct Fe<S: Simd>(pub [S::V; 5]);

impl<S: Simd> Fe<S> {
    /// constant with the given limbs in every lane
    #[inline(always)]
    pub unsafe fn c(l: [u64; 5]) -> Self {
        Fe([S::splat(l[0]), S::splat(l[1]), S::splat(l[2]), S::splat(l[3]), S::splat(l[4])])
    }
    #[inline(always)]
    pub unsafe fn zero() -> Self { Self::c([0; 5]) }
    #[inline(always)]
    pub unsafe fn one() -> Self { Self::c([1, 0, 0, 0, 0]) }
    /// lanes with bit set in m take b
    #[inline(always)]
    pub unsafe fn blend(m: u8, a: &Self, b: &Self) -> Self {
        Fe(core::array::from_fn(|k| S::blend(m, a.0[k], b.0[k])))
    }
}

/// a + b limb by limb, no carry: the bound of each limb is the sum of the input bounds.
#[inline(always)]
pub unsafe fn add<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::add(a.0[k], b.0[k])))
}

/// a - b limb by limb; the caller shows b <= a limb by limb (no wrap).
#[inline(always)]
pub unsafe fn sub_raw<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::sub(a.0[k], b.0[k])))
}

/// a + 2p - b. Needs b limbs <= 2^52 - 38 (true for class C). Result limbs < a + 2^52.
#[inline(always)]
pub unsafe fn sub2<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::sub(S::add(a.0[k], S::splat(P2[k])), b.0[k])))
}

/// a + 32p - b. Needs b limbs <= 2^56 - 608 (true for class U). Result limbs < a + 2^56.
#[inline(always)]
pub unsafe fn sub32<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::sub(S::add(a.0[k], S::splat(P32[k])), b.0[k])))
}

/// 2p - b for b in class C: limbs in [2^51 - 2^18 - 38, 2^52 - 38], so the result is in class M.
#[inline(always)]
pub unsafe fn neg<S: Simd>(b: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::sub(S::splat(P2[k]), b.0[k])))
}

/// 2a limb by limb (shift): bound doubles.
#[inline(always)]
pub unsafe fn dbl<S: Simd>(a: &Fe<S>) -> Fe<S> {
    Fe(core::array::from_fn(|k| S::shl::<1>(a.0[k])))
}

/// Parallel carry. In: any limbs < 2^64. Out: class C.
/// c_k = l_k >> 51 < 2^13; r_k = (l_k mod 2^51) + c_(k-1) < 2^51 + 2^13 (k >= 1);
/// r_0 = (l_0 mod 2^51) + 19 c_4 < 2^51 + 19*2^13 < 2^51 + 2^18. The value changes by
/// c_4 (19 - 2^255) == 0 (mod p). 19 c_4 < 2^18 is formed exactly by vpmadd52luq (both factors < 2^52,
/// product < 2^52, so the low half is the whole product).
#[inline(always)]
pub unsafe fn carry<S: Simd>(a: Fe<S>) -> Fe<S> {
    let m = S::splat(M51);
    let [l0, l1, l2, l3, l4] = a.0;
    let c0 = S::shr::<51>(l0);
    let c1 = S::shr::<51>(l1);
    let c2 = S::shr::<51>(l2);
    let c3 = S::shr::<51>(l3);
    let c4 = S::shr::<51>(l4);
    Fe([
        S::lo(S::and(l0, m), c4, S::splat(19)),
        S::add(S::and(l1, m), c0),
        S::add(S::and(l2, m), c1),
        S::add(S::and(l3, m), c2),
        S::add(S::and(l4, m), c3),
    ])
}

/// 19 x as (x << 4) + (x << 1) + x; needs x < 2^59.
#[inline(always)]
unsafe fn m19<S: Simd>(x: S::V) -> S::V {
    S::add(S::add(S::shl::<4>(x), S::shl::<1>(x)), x)
}

/// Product, unreduced. In: a, b class M. Out: class U (limbs < 267*2^52).
///
/// a_i b_j < 2^104 = lo + 2^52 hi with lo, hi < 2^52; in radix 2^51 lo sits at position i+j with
/// weight 1 and hi at position i+j+1 with weight 2. With n(k) = number of pairs i+j = k (1,2,3,4,5,4,3,2,1):
///   e_k = A_k + 2 B_k,  A_k = sum lo (< n(k) 2^52),  B_k = sum hi over i+j+1 = k (< n(k-1) 2^52).
/// Upper positions: e_5 < (4+10) 2^52, e_6 < (3+8) 2^52, e_7 < (2+6) 2^52, e_8 < (1+4) 2^52, e_9 < 2*2^52.
/// Lower positions: e_0 < 1*2^52, e_1 < 4*2^52, e_2 < 7*2^52, e_3 < 10*2^52, e_4 < 13*2^52.
/// 2^255 = 19 (mod p), so out_k = e_k + 19 e_(k+5): out_0 < (1 + 19*14) 2^52 = 267*2^52, out_1 < (4 + 19*11) 2^52,
/// out_2 < (7 + 19*8) 2^52, out_3 < (10 + 19*5) 2^52, out_4 < (13 + 19*2) 2^52; all < 267*2^52 < 2^60.06.
/// 19 x is formed as 16x + 2x + x with x < 14*2^52 < 2^56, no overflow.
#[inline(always)]
pub unsafe fn mul_u<S: Simd>(x: &Fe<S>, y: &Fe<S>) -> Fe<S> {
    let x = &x.0;
    let y = &y.0;
    let z = S::zero();
    let (mut a0, mut a1, mut a2, mut a3, mut a4, mut a5, mut a6, mut a7, mut a8) = (z, z, z, z, z, z, z, z, z);
    let (mut b1, mut b2, mut b3, mut b4, mut b5, mut b6, mut b7, mut b8, mut b9) = (z, z, z, z, z, z, z, z, z);
    macro_rules! p {
        ($i:expr, $j:expr, $a:ident, $b:ident) => {
            $a = S::lo($a, x[$i], y[$j]);
            $b = S::hi($b, x[$i], y[$j]);
        };
    }
    p!(0, 0, a0, b1);
    p!(0, 1, a1, b2); p!(1, 0, a1, b2);
    p!(0, 2, a2, b3); p!(1, 1, a2, b3); p!(2, 0, a2, b3);
    p!(0, 3, a3, b4); p!(1, 2, a3, b4); p!(2, 1, a3, b4); p!(3, 0, a3, b4);
    p!(0, 4, a4, b5); p!(1, 3, a4, b5); p!(2, 2, a4, b5); p!(3, 1, a4, b5); p!(4, 0, a4, b5);
    p!(1, 4, a5, b6); p!(2, 3, a5, b6); p!(3, 2, a5, b6); p!(4, 1, a5, b6);
    p!(2, 4, a6, b7); p!(3, 3, a6, b7); p!(4, 2, a6, b7);
    p!(3, 4, a7, b8); p!(4, 3, a7, b8);
    p!(4, 4, a8, b9);
    fold::<S>([a0, a1, a2, a3, a4, a5, a6, a7, a8, z], [z, b1, b2, b3, b4, b5, b6, b7, b8, b9])
}

/// Square, unreduced. In: class M. Out: class U, same bounds as mul_u (the position sums are equal).
/// Diagonal products x_i^2: lo weight 1 at 2i, hi weight 2 at 2i+1. Cross products 2 x_i x_j (i<j):
/// lo weight 2 at i+j, hi weight 4 at i+j+1. Accumulators: a (weight 1), b (weight 2), c (weight 4);
/// e_k = a_k + 2 (b_k + 2 c_k) has the same bound as in mul_u.
#[inline(always)]
pub unsafe fn sq_u<S: Simd>(x: &Fe<S>) -> Fe<S> {
    let x = &x.0;
    let z = S::zero();
    // weight-1 (diagonal lo) at even positions
    let a0 = S::lo(z, x[0], x[0]);
    let a2 = S::lo(z, x[1], x[1]);
    let a4 = S::lo(z, x[2], x[2]);
    let a6 = S::lo(z, x[3], x[3]);
    let a8 = S::lo(z, x[4], x[4]);
    // weight 2: cross lo at i+j, diagonal hi at 2i+1
    let mut b1 = S::hi(z, x[0], x[0]);
    let mut b3 = S::hi(z, x[1], x[1]);
    let mut b5 = S::hi(z, x[2], x[2]);
    let mut b7 = S::hi(z, x[3], x[3]);
    let b9 = S::hi(z, x[4], x[4]);
    b1 = S::lo(b1, x[0], x[1]);
    let b2 = S::lo(z, x[0], x[2]);
    b3 = S::lo(b3, x[0], x[3]);
    b3 = S::lo(b3, x[1], x[2]);
    let mut b4 = S::lo(z, x[0], x[4]);
    b4 = S::lo(b4, x[1], x[3]);
    b5 = S::lo(b5, x[1], x[4]);
    b5 = S::lo(b5, x[2], x[3]);
    let b6 = S::lo(z, x[2], x[4]);
    b7 = S::lo(b7, x[3], x[4]);
    // weight 4: cross hi at i+j+1
    let c2 = S::hi(z, x[0], x[1]);
    let c3 = S::hi(z, x[0], x[2]);
    let mut c4 = S::hi(z, x[0], x[3]);
    c4 = S::hi(c4, x[1], x[2]);
    let mut c5 = S::hi(z, x[0], x[4]);
    c5 = S::hi(c5, x[1], x[3]);
    let mut c6 = S::hi(z, x[1], x[4]);
    c6 = S::hi(c6, x[2], x[3]);
    let c7 = S::hi(z, x[2], x[4]);
    let c8 = S::hi(z, x[3], x[4]);
    // b_k + 2 c_k
    let w2 = S::add(b2, S::shl::<1>(c2));
    let w3 = S::add(b3, S::shl::<1>(c3));
    let w4 = S::add(b4, S::shl::<1>(c4));
    let w5 = S::add(b5, S::shl::<1>(c5));
    let w6 = S::add(b6, S::shl::<1>(c6));
    let w7 = S::add(b7, S::shl::<1>(c7));
    let w8 = S::shl::<1>(c8);
    fold::<S>([a0, z, a2, z, a4, z, a6, z, a8, z], [z, b1, w2, w3, w4, w5, w6, w7, w8, b9])
}

/// e_k = a_k + 2 b_k (k = 0..9), then out_k = e_k + 19 e_(k+5). Bounds: see mul_u.
#[inline(always)]
unsafe fn fold<S: Simd>(a: [S::V; 10], b: [S::V; 10]) -> Fe<S> {
    let e = |k: usize| S::add(a[k], S::shl::<1>(b[k]));
    // e_5 < 14*2^52 < 2^56 so 19 e_5 < 2^61; e_0..e_4 < 13*2^52; the sums stay below 2^61.
    Fe([
        S::add(a[0], m19::<S>(e(5))),
        S::add(e(1), m19::<S>(e(6))),
        S::add(e(2), m19::<S>(e(7))),
        S::add(e(3), m19::<S>(e(8))),
        S::add(e(4), m19::<S>(S::shl::<1>(b[9]))),
    ])
}

/// Product with carry: class M inputs, class C output.
#[inline(always)]
pub unsafe fn mul<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> Fe<S> { carry(mul_u(a, b)) }
/// Square with carry: class M input, class C output.
#[inline(always)]
pub unsafe fn sq<S: Simd>(a: &Fe<S>) -> Fe<S> { carry(sq_u(a)) }
/// k successive squarings: class M input, class C output.
#[inline(always)]
pub unsafe fn sqn<S: Simd>(a: &Fe<S>, k: u32) -> Fe<S> {
    let mut t = sq(a);
    for _ in 1..k {
        t = sq(&t);
    }
    t
}

/// Canonical residue. In: limbs < 2^52 (class M). A sequential carry (19 times the carry out of limb 4
/// folded into limb 0, value unchanged mod p) leaves l0 < 2^51, l1 <= 2^51, l2..l4 < 2^51, so the value
/// h < 2^255 + 2^102 < 2p. Then q = floor((h + 19) / 2^255) in {0,1} by a carry chain,
/// and h - q p = h + 19 q - q 2^255: add 19q, carry through, drop bit 255. Out: class F.
#[inline(always)]
pub unsafe fn canon<S: Simd>(a: &Fe<S>) -> Fe<S> {
    let m = S::splat(M51);
    let [mut l0, mut l1, mut l2, mut l3, mut l4] = a.0;
    // first make every limb < 2^51 except the carry into limb 0, sequentially
    l1 = S::add(l1, S::shr::<51>(l0)); l0 = S::and(l0, m);
    l2 = S::add(l2, S::shr::<51>(l1)); l1 = S::and(l1, m);
    l3 = S::add(l3, S::shr::<51>(l2)); l2 = S::and(l2, m);
    l4 = S::add(l4, S::shr::<51>(l3)); l3 = S::and(l3, m);
    l0 = S::lo(l0, S::shr::<51>(l4), S::splat(19)); l4 = S::and(l4, m);
    // now l0 < 2^51 + 2*19, l1..l4 < 2^51: h < 2^255 + 38 < 2p
    l1 = S::add(l1, S::shr::<51>(l0)); l0 = S::and(l0, m);
    // l1 <= 2^51: all limbs < 2^52 still, h < 2p
    let mut q = S::shr::<51>(S::add(l0, S::splat(19)));
    q = S::shr::<51>(S::add(l1, q));
    q = S::shr::<51>(S::add(l2, q));
    q = S::shr::<51>(S::add(l3, q));
    q = S::shr::<51>(S::add(l4, q));
    l0 = S::lo(l0, q, S::splat(19));
    l1 = S::add(l1, S::shr::<51>(l0)); l0 = S::and(l0, m);
    l2 = S::add(l2, S::shr::<51>(l1)); l1 = S::and(l1, m);
    l3 = S::add(l3, S::shr::<51>(l2)); l2 = S::and(l2, m);
    l4 = S::add(l4, S::shr::<51>(l3)); l3 = S::and(l3, m);
    l4 = S::and(l4, m);
    Fe([l0, l1, l2, l3, l4])
}

/// lanes where a == b (mod p); inputs class M
#[inline(always)]
pub unsafe fn eq<S: Simd>(a: &Fe<S>, b: &Fe<S>) -> u8 {
    let x = canon(a);
    let y = canon(b);
    S::eq(x.0[0], y.0[0]) & S::eq(x.0[1], y.0[1]) & S::eq(x.0[2], y.0[2]) & S::eq(x.0[3], y.0[3]) & S::eq(x.0[4], y.0[4])
}

/// lanes where a == 0 (mod p); input class M
#[inline(always)]
pub unsafe fn is_zero<S: Simd>(a: &Fe<S>) -> u8 {
    let x = canon(a);
    let z = S::zero();
    S::eq(S::or(S::or(x.0[0], x.0[1]), S::or(S::or(x.0[2], x.0[3]), x.0[4])), z)
}

/// lanes where the canonical value is odd ("negative" in RFC 8032 terms); input class M
#[inline(always)]
pub unsafe fn is_odd<S: Simd>(a: &Fe<S>) -> u8 {
    let x = canon(a);
    S::eq(S::and(x.0[0], S::splat(1)), S::splat(1))
}

/// 32-byte little-endian words (w0..w3 per lane) to limbs, bit 255 ignored: limbs < 2^51 (class C),
/// value in [0, 2^255) (not necessarily < p, exactly like FieldElement51::from_bytes).
#[inline(always)]
pub unsafe fn from_words<S: Simd>(w: &[S::V; 4]) -> Fe<S> {
    let m = S::splat(M51);
    Fe([
        S::and(w[0], m),
        S::and(S::or(S::shr::<51>(w[0]), S::shl::<13>(w[1])), m),
        S::and(S::or(S::shr::<38>(w[1]), S::shl::<26>(w[2])), m),
        S::and(S::or(S::shr::<25>(w[2]), S::shl::<39>(w[3])), m),
        S::and(S::shr::<12>(w[3]), m),
    ])
}

/// class F limbs to four little-endian 64-bit words (bit 255 = 0)
#[inline(always)]
pub unsafe fn to_words<S: Simd>(a: &Fe<S>) -> [S::V; 4] {
    let l = &a.0;
    [
        S::or(l[0], S::shl::<51>(l[1])),
        S::or(S::shr::<13>(l[1]), S::shl::<38>(l[2])),
        S::or(S::shr::<26>(l[2]), S::shl::<25>(l[3])),
        S::or(S::shr::<39>(l[3]), S::shl::<12>(l[4])),
    ]
}

/// (a^(2^250 - 1), a^11): the addition chain of curve25519-dalek (FieldElement51::pow22501).
/// In: class M. Out: class C.
#[inline(always)]
pub unsafe fn pow22501<S: Simd>(a: &Fe<S>) -> (Fe<S>, Fe<S>) {
    let t0 = sq(a);
    let t1 = sqn(&t0, 2);
    let t2 = mul(a, &t1);
    let t3 = mul(&t0, &t2);
    let t4 = sq(&t3);
    let t5 = mul(&t2, &t4);
    let t6 = sqn(&t5, 5);
    let t7 = mul(&t6, &t5);
    let t8 = sqn(&t7, 10);
    let t9 = mul(&t8, &t7);
    let t10 = sqn(&t9, 20);
    let t11 = mul(&t10, &t9);
    let t12 = sqn(&t11, 10);
    let t13 = mul(&t12, &t7);
    let t14 = sqn(&t13, 50);
    let t15 = mul(&t14, &t13);
    let t16 = sqn(&t15, 100);
    let t17 = mul(&t16, &t15);
    let t18 = sqn(&t17, 50);
    let t19 = mul(&t18, &t13);
    (t19, t3)
}

/// a^(p-2) = 1/a (0 for a = 0). In: class M. Out: class C.
#[inline(always)]
pub unsafe fn invert<S: Simd>(a: &Fe<S>) -> Fe<S> {
    let (t19, t3) = pow22501(a);
    mul(&sqn(&t19, 5), &t3)
}

/// a^((p-5)/8). In: class M. Out: class C.
#[inline(always)]
pub unsafe fn pow_p58<S: Simd>(a: &Fe<S>) -> Fe<S> {
    let (t19, _) = pow22501(a);
    mul(a, &sqn(&t19, 2))
}

/// sqrt(-1) and the curve constants d and 2d (canonical limbs)
pub const SQRT_M1: [u64; 5] = [1718705420411056, 234908883556509, 2233514472574048, 2117202627021982, 765476049583133];
pub const EDWARDS_D: [u64; 5] = [929955233495203, 466365720129213, 1662059464998953, 2033849074728123, 1442794654840575];
pub const EDWARDS_D2: [u64; 5] = [1859910466990425, 932731440258426, 1072319116312658, 1815898335770999, 633789495995903];

/// Exactly FieldElement::sqrt_ratio_i of curve25519-dalek 4.1.3 / solana-ed25519 0.2.4:
/// returns (lanes where u/v is a nonzero square or u = 0 [the `was_nonzero_square` choice], r) with r the
/// non-negative (even) root in the success case. In: class M. Out: class C.
#[inline(always)]
pub unsafe fn sqrt_ratio_i<S: Simd>(u: &Fe<S>, v: &Fe<S>) -> (u8, Fe<S>) {
    let i = Fe::<S>::c(SQRT_M1);
    let v3 = mul(&sq(v), v);
    let v7 = mul(&sq(&v3), v);
    let mut r = mul(&mul(u, &v3), &pow_p58(&mul(u, &v7)));
    let check = mul(v, &sq(&r));
    let nu = neg(&carry(*u));
    let correct = eq(&check, u);
    let flipped = eq(&check, &nu);
    let flipped_i = eq(&check, &mul(&nu, &i));
    let r_prime = mul(&i, &r);
    r = Fe::blend(flipped | flipped_i, &r, &r_prime);
    let negative = is_odd(&r);
    r = Fe::blend(negative, &r, &carry(neg(&r)));
    (correct | flipped, r)
}
