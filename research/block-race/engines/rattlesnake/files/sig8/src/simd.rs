//! Vector abstraction: one unsigned 64-bit lane per signature.
//! `Z` = 8 lanes (zmm), `Y` = 4 lanes (ymm; on Zen 4 a ymm operation costs half a zmm operation).
//! Every function is `#[inline(always)]`; it must only run after being inlined into a function
//! compiled with the target features avx512f, avx512vl, avx512dq, avx512bw and avx512ifma
//! (see `crate::FEATURES`); the public entry points check the features at run time.
#![allow(clippy::missing_safety_doc)]
use core::arch::x86_64::*;

pub trait Simd: Copy + 'static {
    type V: Copy;
    const LANES: usize;
    /// mask with one bit per lane
    const FULL: u8;
    unsafe fn zero() -> Self::V;
    unsafe fn splat(x: u64) -> Self::V;
    unsafe fn add(a: Self::V, b: Self::V) -> Self::V;
    unsafe fn sub(a: Self::V, b: Self::V) -> Self::V;
    unsafe fn and(a: Self::V, b: Self::V) -> Self::V;
    unsafe fn or(a: Self::V, b: Self::V) -> Self::V;
    unsafe fn xor(a: Self::V, b: Self::V) -> Self::V;
    unsafe fn shr<const N: u32>(a: Self::V) -> Self::V;
    unsafe fn shl<const N: u32>(a: Self::V) -> Self::V;
    unsafe fn ror<const N: i32>(a: Self::V) -> Self::V;
    /// bitwise ternary logic (vpternlogq)
    unsafe fn tern<const IMM: i32>(a: Self::V, b: Self::V, c: Self::V) -> Self::V;
    /// acc + low 52 bits of (a mod 2^52)(b mod 2^52)   (vpmadd52luq)
    unsafe fn lo(acc: Self::V, a: Self::V, b: Self::V) -> Self::V;
    /// acc + high 52 bits of (a mod 2^52)(b mod 2^52)  (vpmadd52huq)
    unsafe fn hi(acc: Self::V, a: Self::V, b: Self::V) -> Self::V;
    /// lanes where a == b
    unsafe fn eq(a: Self::V, b: Self::V) -> u8;
    /// lanes where the signed 64-bit value is negative
    unsafe fn neg_mask(a: Self::V) -> u8;
    /// lanes whose bit is set in m take b, the others a
    unsafe fn blend(m: u8, a: Self::V, b: Self::V) -> Self::V;
    unsafe fn load(p: *const u64) -> Self::V;
    unsafe fn store(p: *mut u64, v: Self::V);
    /// base[idx[l]] for every lane (64-bit indices, element size 8)
    unsafe fn gather(base: *const u64, idx: Self::V) -> Self::V;
    /// byte order of every 64-bit lane reversed
    unsafe fn bswap(a: Self::V) -> Self::V;
    /// sign-extend LANES signed bytes (from the low bytes of x) to 64-bit lanes
    unsafe fn from_i8(x: u64) -> Self::V;
    /// absolute value of signed 64-bit lanes
    unsafe fn abs(a: Self::V) -> Self::V;
    /// lanes (0,1,2,3) -> (1,0,3,2) in every group of four
    unsafe fn swap1(a: Self::V) -> Self::V;
    /// lanes (0,1,2,3) -> (2,3,0,1) in every group of four
    unsafe fn swap2(a: Self::V) -> Self::V;
}

#[derive(Clone, Copy)]
pub struct Z;
#[derive(Clone, Copy)]
pub struct Y;

impl Simd for Z {
    type V = __m512i;
    const LANES: usize = 8;
    const FULL: u8 = 0xff;
    #[inline(always)] unsafe fn zero() -> __m512i { _mm512_setzero_si512() }
    #[inline(always)] unsafe fn splat(x: u64) -> __m512i { _mm512_set1_epi64(x as i64) }
    #[inline(always)] unsafe fn add(a: __m512i, b: __m512i) -> __m512i { _mm512_add_epi64(a, b) }
    #[inline(always)] unsafe fn sub(a: __m512i, b: __m512i) -> __m512i { _mm512_sub_epi64(a, b) }
    #[inline(always)] unsafe fn and(a: __m512i, b: __m512i) -> __m512i { _mm512_and_si512(a, b) }
    #[inline(always)] unsafe fn or(a: __m512i, b: __m512i) -> __m512i { _mm512_or_si512(a, b) }
    #[inline(always)] unsafe fn xor(a: __m512i, b: __m512i) -> __m512i { _mm512_xor_si512(a, b) }
    #[inline(always)] unsafe fn shr<const N: u32>(a: __m512i) -> __m512i { _mm512_srli_epi64::<N>(a) }
    #[inline(always)] unsafe fn shl<const N: u32>(a: __m512i) -> __m512i { _mm512_slli_epi64::<N>(a) }
    #[inline(always)] unsafe fn ror<const N: i32>(a: __m512i) -> __m512i { _mm512_ror_epi64::<N>(a) }
    #[inline(always)] unsafe fn tern<const IMM: i32>(a: __m512i, b: __m512i, c: __m512i) -> __m512i { _mm512_ternarylogic_epi64::<IMM>(a, b, c) }
    #[inline(always)] unsafe fn lo(acc: __m512i, a: __m512i, b: __m512i) -> __m512i { _mm512_madd52lo_epu64(acc, a, b) }
    #[inline(always)] unsafe fn hi(acc: __m512i, a: __m512i, b: __m512i) -> __m512i { _mm512_madd52hi_epu64(acc, a, b) }
    #[inline(always)] unsafe fn eq(a: __m512i, b: __m512i) -> u8 { _mm512_cmpeq_epi64_mask(a, b) }
    #[inline(always)] unsafe fn neg_mask(a: __m512i) -> u8 { _mm512_movepi64_mask(a) }
    #[inline(always)] unsafe fn blend(m: u8, a: __m512i, b: __m512i) -> __m512i { _mm512_mask_blend_epi64(m, a, b) }
    #[inline(always)] unsafe fn load(p: *const u64) -> __m512i { _mm512_loadu_si512(p as *const _) }
    #[inline(always)] unsafe fn store(p: *mut u64, v: __m512i) { _mm512_storeu_si512(p as *mut _, v) }
    #[inline(always)] unsafe fn gather(base: *const u64, idx: __m512i) -> __m512i { _mm512_i64gather_epi64::<8>(idx, base as *const _) }
    #[inline(always)] unsafe fn bswap(a: __m512i) -> __m512i {
        let m = _mm512_set_epi64(
            0x08090a0b0c0d0e0f, 0x0001020304050607, 0x08090a0b0c0d0e0f, 0x0001020304050607,
            0x08090a0b0c0d0e0f, 0x0001020304050607, 0x08090a0b0c0d0e0f, 0x0001020304050607);
        _mm512_shuffle_epi8(a, m)
    }
    #[inline(always)] unsafe fn from_i8(x: u64) -> __m512i { _mm512_cvtepi8_epi64(_mm_cvtsi64_si128(x as i64)) }
    #[inline(always)] unsafe fn abs(a: __m512i) -> __m512i { _mm512_abs_epi64(a) }
    #[inline(always)] unsafe fn swap1(a: __m512i) -> __m512i { _mm512_permutex_epi64::<0xB1>(a) }
    #[inline(always)] unsafe fn swap2(a: __m512i) -> __m512i { _mm512_permutex_epi64::<0x4E>(a) }
}

impl Simd for Y {
    type V = __m256i;
    const LANES: usize = 4;
    const FULL: u8 = 0x0f;
    #[inline(always)] unsafe fn zero() -> __m256i { _mm256_setzero_si256() }
    #[inline(always)] unsafe fn splat(x: u64) -> __m256i { _mm256_set1_epi64x(x as i64) }
    #[inline(always)] unsafe fn add(a: __m256i, b: __m256i) -> __m256i { _mm256_add_epi64(a, b) }
    #[inline(always)] unsafe fn sub(a: __m256i, b: __m256i) -> __m256i { _mm256_sub_epi64(a, b) }
    #[inline(always)] unsafe fn and(a: __m256i, b: __m256i) -> __m256i { _mm256_and_si256(a, b) }
    #[inline(always)] unsafe fn or(a: __m256i, b: __m256i) -> __m256i { _mm256_or_si256(a, b) }
    #[inline(always)] unsafe fn xor(a: __m256i, b: __m256i) -> __m256i { _mm256_xor_si256(a, b) }
    // the AVX2 forms take an i32 constant; the AVX-512VL forms take u32 (full mask = plain shift)
    #[inline(always)] unsafe fn shr<const N: u32>(a: __m256i) -> __m256i { _mm256_maskz_srli_epi64::<N>(0xff, a) }
    #[inline(always)] unsafe fn shl<const N: u32>(a: __m256i) -> __m256i { _mm256_maskz_slli_epi64::<N>(0xff, a) }
    #[inline(always)] unsafe fn ror<const N: i32>(a: __m256i) -> __m256i { _mm256_ror_epi64::<N>(a) }
    #[inline(always)] unsafe fn tern<const IMM: i32>(a: __m256i, b: __m256i, c: __m256i) -> __m256i { _mm256_ternarylogic_epi64::<IMM>(a, b, c) }
    #[inline(always)] unsafe fn lo(acc: __m256i, a: __m256i, b: __m256i) -> __m256i { _mm256_madd52lo_epu64(acc, a, b) }
    #[inline(always)] unsafe fn hi(acc: __m256i, a: __m256i, b: __m256i) -> __m256i { _mm256_madd52hi_epu64(acc, a, b) }
    #[inline(always)] unsafe fn eq(a: __m256i, b: __m256i) -> u8 { _mm256_cmpeq_epi64_mask(a, b) }
    #[inline(always)] unsafe fn neg_mask(a: __m256i) -> u8 { _mm256_movepi64_mask(a) }
    #[inline(always)] unsafe fn blend(m: u8, a: __m256i, b: __m256i) -> __m256i { _mm256_mask_blend_epi64(m, a, b) }
    #[inline(always)] unsafe fn load(p: *const u64) -> __m256i { _mm256_loadu_si256(p as *const _) }
    #[inline(always)] unsafe fn store(p: *mut u64, v: __m256i) { _mm256_storeu_si256(p as *mut _, v) }
    #[inline(always)] unsafe fn gather(base: *const u64, idx: __m256i) -> __m256i { _mm256_i64gather_epi64::<8>(base as *const _, idx) }
    #[inline(always)] unsafe fn bswap(a: __m256i) -> __m256i {
        let m = _mm256_set_epi64x(0x08090a0b0c0d0e0f, 0x0001020304050607, 0x08090a0b0c0d0e0f, 0x0001020304050607);
        _mm256_shuffle_epi8(a, m)
    }
    #[inline(always)] unsafe fn from_i8(x: u64) -> __m256i { _mm256_cvtepi8_epi64(_mm_cvtsi64_si128(x as i64)) }
    #[inline(always)] unsafe fn abs(a: __m256i) -> __m256i { _mm256_abs_epi64(a) }
    #[inline(always)] unsafe fn swap1(a: __m256i) -> __m256i { _mm256_permute4x64_epi64::<0xB1>(a) }
    #[inline(always)] unsafe fn swap2(a: __m256i) -> __m256i { _mm256_permute4x64_epi64::<0x4E>(a) }
}
