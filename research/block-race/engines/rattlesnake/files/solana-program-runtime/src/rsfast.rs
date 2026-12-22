//! THROWAWAY PROTOTYPE (unproved): faster host work behind run-time option bits.
//! Environment variable RS_SYS (decimal bit mask). 0 or unset = stock code paths.
#![allow(missing_docs, static_mut_refs, clippy::all)]
use {
    solana_pubkey::{MAX_SEED_LEN, MAX_SEEDS, Pubkey, PubkeyError, bytes_are_curve_point},
    std::{
        arch::x86_64::*,
        cell::Cell,
        mem::MaybeUninit,
        sync::atomic::{AtomicU32, Ordering::Relaxed},
    },
};

/// program addresses: one stack buffer, SHA-NI, shared prefix between bumps, no allocation
pub const PDA_HASH: u32 = 1;
/// exact memo of "is this 32-byte string a curve point" (needs PDA_HASH)
pub const PDA_MEMO: u32 = 2;
/// Jacobi symbol instead of the 254-squaring exponentiation (needs PDA_HASH)
pub const PDA_JACOBI: u32 = 4;
/// memcpy / memmove / memcmp / memset syscalls
pub const MEMOPS: u32 = 8;
/// CPI host work
pub const CPI: u32 = 16;
/// log lines
pub const LOGS: u32 = 32;
/// other small syscalls (sysvars, curve validation)
pub const MISC: u32 = 64;
/// neighbour-first region search in solana-sbpf
pub const NEAR: u32 = 128;
/// check every shortcut against the stock function and panic on a difference (slow)
pub const CHECK: u32 = 1 << 20;
/// count events
pub const COUNT: u32 = 1 << 21;
const UNSET: u32 = 1 << 31;

static OPT: AtomicU32 = AtomicU32::new(UNSET);
pub static mut CNT: [u64; 32] = [0; 32];

#[cold]
#[inline(never)]
fn init() -> u32 {
    let v = std::env::var("RS_SYS")
        .ok()
        .map_or(0, |s| s.parse::<u32>().expect("RS_SYS"))
        & !UNSET;
    OPT.store(v, Relaxed);
    solana_sbpf::memory_region::NEAR.store(v & NEAR != 0, Relaxed);
    v
}
#[inline(always)]
pub fn opts() -> u32 {
    let v = OPT.load(Relaxed);
    if v & UNSET != 0 { init() } else { v }
}
#[inline(always)]
pub fn on(bit: u32) -> bool {
    opts() & bit != 0
}
#[inline(always)]
pub fn count(i: usize, n: u64) {
    if on(COUNT) {
        unsafe { CNT[i] += n }
    }
}
#[cold]
pub fn cold() {}
static mut LAST: u64 = 0;
static mut TX: u32 = 0;
static mut TRACE: Vec<(u32, [u8; 32])> = Vec::new();
pub fn tx_start() {
    if on(COUNT) {
        unsafe { TX += 1 }
    }
}
fn trace_out() {
    if let Ok(f) = std::env::var("RS_PDATRACE") {
        let mut v = Vec::new();
        for (t, d) in unsafe { (*std::ptr::addr_of!(TRACE)).iter() } {
            v.extend_from_slice(&t.to_le_bytes());
            v.extend_from_slice(d);
        }
        std::fs::write(f, v).unwrap();
    }
}
/// start of a timed stretch (only with COUNT)
#[inline(always)]
pub fn mark() {
    if on(COUNT) {
        unsafe { LAST = _rdtsc() }
    }
}
/// add the cycles since the last mark or segment to counter i
#[inline(always)]
pub fn seg(i: usize) {
    if on(COUNT) {
        unsafe {
            let t = _rdtsc();
            CNT[i] += t - LAST;
            LAST = _rdtsc();
        }
    }
}
/// keys.iter().position(|k| *k == key)
#[inline(always)]
pub fn position(keys: &[&Pubkey], key: &Pubkey) -> Option<usize> {
    let w = |k: &Pubkey| -> [u64; 4] { unsafe { std::ptr::from_ref(k).cast::<[u64; 4]>().read_unaligned() } };
    let k = w(key);
    keys.iter().position(|x| {
        let x = w(x);
        x[0] == k[0] && x[1] == k[1] && x[2] == k[2] && x[3] == k[3]
    })
}
pub fn report() -> String {
    trace_out();
    format!("{{\"rs_sys\":{},\"cnt\":{:?}}}", opts(), unsafe { &CNT[..] })
}

// ------------------------------------------------------------------ SHA-256
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

#[inline(always)]
pub fn sha_ni() -> bool {
    std::is_x86_feature_detected!("sha")
        && std::is_x86_feature_detected!("ssse3")
        && std::is_x86_feature_detected!("sse4.1")
}

/// Same algorithm as the x86 back end of the sha2 crate.
#[target_feature(enable = "sha,sse2,ssse3,sse4.1")]
unsafe fn compress(state: &mut [u32; 8], mut p: *const u8, n: usize) {
    unsafe {
        let mask = _mm_set_epi64x(0x0C0D_0E0F_0809_0A0Bu64 as i64, 0x0405_0607_0001_0203u64 as i64);
        let sp: *const __m128i = state.as_ptr().cast();
        let dcba = _mm_loadu_si128(sp);
        let hgfe = _mm_loadu_si128(sp.add(1));
        let cdab = _mm_shuffle_epi32(dcba, 0xB1);
        let efgh = _mm_shuffle_epi32(hgfe, 0x1B);
        let mut abef = _mm_alignr_epi8(cdab, efgh, 8);
        let mut cdgh = _mm_blend_epi16(efgh, cdab, 0xF0);
        macro_rules! r4 {
            ($w:expr, $i:expr) => {{
                let t1 = _mm_add_epi32($w, _mm_loadu_si128(K.as_ptr().add(4 * $i).cast()));
                cdgh = _mm_sha256rnds2_epu32(cdgh, abef, t1);
                abef = _mm_sha256rnds2_epu32(abef, cdgh, _mm_shuffle_epi32(t1, 0x0E));
            }};
        }
        macro_rules! s4 {
            ($a:ident,$b:ident,$c:ident,$d:ident,$i:expr) => {{
                let t = _mm_add_epi32(_mm_sha256msg1_epu32($a, $b), _mm_alignr_epi8($d, $c, 4));
                $a = _mm_sha256msg2_epu32(t, $d);
                r4!($a, $i);
            }};
        }
        for _ in 0..n {
            let (a0, c0) = (abef, cdgh);
            let mut w0 = _mm_shuffle_epi8(_mm_loadu_si128(p.cast()), mask);
            let mut w1 = _mm_shuffle_epi8(_mm_loadu_si128(p.add(16).cast()), mask);
            let mut w2 = _mm_shuffle_epi8(_mm_loadu_si128(p.add(32).cast()), mask);
            let mut w3 = _mm_shuffle_epi8(_mm_loadu_si128(p.add(48).cast()), mask);
            r4!(w0, 0);
            r4!(w1, 1);
            r4!(w2, 2);
            r4!(w3, 3);
            s4!(w0, w1, w2, w3, 4);
            s4!(w1, w2, w3, w0, 5);
            s4!(w2, w3, w0, w1, 6);
            s4!(w3, w0, w1, w2, 7);
            s4!(w0, w1, w2, w3, 8);
            s4!(w1, w2, w3, w0, 9);
            s4!(w2, w3, w0, w1, 10);
            s4!(w3, w0, w1, w2, 11);
            s4!(w0, w1, w2, w3, 12);
            s4!(w1, w2, w3, w0, 13);
            s4!(w2, w3, w0, w1, 14);
            s4!(w3, w0, w1, w2, 15);
            abef = _mm_add_epi32(abef, a0);
            cdgh = _mm_add_epi32(cdgh, c0);
            p = p.add(64);
        }
        let feba = _mm_shuffle_epi32(abef, 0x1B);
        let dchg = _mm_shuffle_epi32(cdgh, 0xB1);
        let sp: *mut __m128i = state.as_mut_ptr().cast();
        _mm_storeu_si128(sp, _mm_blend_epi16(feba, dchg, 0xF0));
        _mm_storeu_si128(sp.add(1), _mm_alignr_epi8(dchg, feba, 8));
    }
}

// ------------------------------------------------------------------ program address preimage
const MARKER: &[u8; 21] = b"ProgramDerivedAddress";
/// at most 16 seeds of 32 bytes, a bump, the program, the marker and the padding: 576 bytes
pub struct Preimage {
    buf: MaybeUninit<[u8; 640]>,
    len: usize,
    bump_at: usize,
    first: usize,
    blocks: usize,
    state: [u32; 8],
}
impl Preimage {
    /// caller has checked sha_ni()
    #[inline(always)]
    pub fn new() -> Self {
        Self { buf: MaybeUninit::uninit(), len: 0, bump_at: 0, first: 0, blocks: 0, state: H0 }
    }
    /// caller guarantees at most 16 pushes of at most 32 bytes
    #[inline(always)]
    pub fn push(&mut self, s: &[u8]) {
        assert!(self.len + s.len() <= 512);
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), self.buf.as_mut_ptr().cast::<u8>().add(self.len), s.len()) };
        self.len += s.len();
    }
    #[inline(always)]
    pub fn finish(&mut self, with_bump: bool, program_id: &Pubkey) {
        unsafe {
            let p = self.buf.as_mut_ptr().cast::<u8>();
            self.bump_at = self.len;
            let mut n = self.len + with_bump as usize;
            std::ptr::copy_nonoverlapping(program_id.as_ref().as_ptr(), p.add(n), 32);
            n += 32;
            std::ptr::copy_nonoverlapping(MARKER.as_ptr(), p.add(n), 21);
            n += 21;
            let total = (n + 9).div_ceil(64) * 64;
            std::ptr::write_bytes(p.add(n), 0, total - n);
            *p.add(n) = 0x80;
            p.add(total - 8).cast::<u64>().write_unaligned(((n as u64) << 3).to_be());
            // blocks that lie wholly before the bump never change
            self.first = if with_bump { self.bump_at / 64 } else { 0 };
            self.blocks = total / 64;
            if self.first > 0 {
                compress(&mut self.state, p, self.first);
            }
        }
    }
    #[inline(always)]
    fn run(&self) -> [u8; 32] {
        let mut st = self.state;
        unsafe { compress(&mut st, self.buf.as_ptr().cast::<u8>().add(64 * self.first), self.blocks - self.first) };
        let mut o = [0u8; 32];
        for (w, d) in st.iter().zip(o.chunks_exact_mut(4)) {
            d.copy_from_slice(&w.to_be_bytes());
        }
        o
    }
    /// digest without a bump
    #[inline(always)]
    pub fn digest(&self) -> [u8; 32] {
        self.run()
    }
    #[inline(always)]
    pub fn digest_bump(&mut self, bump: u8) -> [u8; 32] {
        unsafe { *self.buf.as_mut_ptr().cast::<u8>().add(self.bump_at) = bump };
        self.run()
    }
}

/// Same result as Pubkey::create_program_address.
pub fn create_program_address(seeds: &[&[u8]], program_id: &Pubkey) -> Result<Pubkey, PubkeyError> {
    if !on(PDA_HASH) || !sha_ni() {
        return Pubkey::create_program_address(seeds, program_id);
    }
    if seeds.len() > MAX_SEEDS || seeds.iter().any(|s| s.len() > MAX_SEED_LEN) {
        return Err(PubkeyError::MaxSeedLengthExceeded);
    }
    let mut pre = Preimage::new();
    for s in seeds {
        pre.push(s);
    }
    pre.finish(false, program_id);
    let d = pre.digest();
    let r = if is_curve_point(&d) { Err(PubkeyError::InvalidSeeds) } else { Ok(Pubkey::from(d)) };
    if on(CHECK) {
        assert_eq!(r, Pubkey::create_program_address(seeds, program_id));
    }
    r
}

// ------------------------------------------------------------------ curve membership
const MEMO_LOG2: u32 = 15;
const MEMO_MASK: u64 = (1 << MEMO_LOG2) - 1;
thread_local! {
    // 32,768 entries of 32 bytes (1 MiB) per thread. The low 15 bits of a key are implied by its
    // position, so they hold the answer: 0 empty, 1 on the curve, 2 not on the curve.
    static MEMO: Cell<*mut [u64; 4]> = const { Cell::new(std::ptr::null_mut()) };
}
/// the memo, allocated and touched before the first use
pub fn ready() {
    let p = memo_new().cast::<u8>();
    for i in (0..32usize << MEMO_LOG2).step_by(4096) {
        unsafe { p.add(i).write_volatile(0) };
    }
}
#[cold]
#[inline(never)]
fn memo_new() -> *mut [u64; 4] {
    unsafe {
        let l = std::alloc::Layout::from_size_align(32usize << MEMO_LOG2, 4096).unwrap();
        let p = std::alloc::alloc_zeroed(l).cast::<[u64; 4]>();
        assert!(!p.is_null());
        MEMO.with(|m| m.set(p));
        p
    }
}

/// Same result as bytes_are_curve_point for a 32-byte input.
#[inline]
pub fn is_curve_point(d: &[u8; 32]) -> bool {
    count(0, 1);
    if on(COUNT) {
        unsafe { (*std::ptr::addr_of_mut!(TRACE)).push((TX, *d)) }
    }
    if !on(PDA_MEMO) {
        return curve_point_compute(d);
    }
    let k = words(d);
    unsafe {
        let mut p = MEMO.with(|m| m.get());
        if p.is_null() {
            p = memo_new();
        }
        let e = &mut *p.add((k[0] & MEMO_MASK) as usize);
        let tag = k[0] & !MEMO_MASK;
        let st = e[0] & MEMO_MASK;
        if st != 0 && (e[0] & !MEMO_MASK) == tag && e[1] == k[1] && e[2] == k[2] && e[3] == k[3] {
            count(1, 1);
            let r = st == 1;
            if on(CHECK) {
                assert_eq!(r, bytes_are_curve_point(d));
            }
            return r;
        }
        if st != 0 {
            count(2, 1);
        }
        let r = curve_point_compute(d);
        *e = [tag | if r { 1 } else { 2 }, k[1], k[2], k[3]];
        r
    }
}

fn curve_point_compute(d: &[u8; 32]) -> bool {
    if on(PDA_JACOBI) {
        if let Some(r) = curve_point_jacobi(d) {
            if on(CHECK) {
                assert_eq!(r, bytes_are_curve_point(d));
            }
            return r;
        }
        count(3, 1);
    }
    bytes_are_curve_point(d)
}

type F = [u64; 4];
const P: F = [0xffff_ffff_ffff_ffed, u64::MAX, u64::MAX, 0x7fff_ffff_ffff_ffff];
/// -121665/121666 mod p
const D: F = [0x75eb_4dca_1359_78a3, 0x0070_0a4d_4141_d8ab, 0x8cc7_4079_7779_e898, 0x5203_6cee_2b6f_fe73];

#[inline(always)]
fn words(d: &[u8; 32]) -> F {
    std::array::from_fn(|i| u64::from_le_bytes(d[8 * i..8 * i + 8].try_into().unwrap()))
}
/// product modulo p, not reduced (below 2^256)
#[inline(always)]
fn mul(a: &F, b: &F) -> F {
    let mut t = [0u64; 8];
    for i in 0..4 {
        let mut c = 0u128;
        for j in 0..4 {
            c += t[i + j] as u128 + a[i] as u128 * b[j] as u128;
            t[i + j] = c as u64;
            c >>= 64;
        }
        t[i + 4] = c as u64;
    }
    let mut r = [0u64; 4];
    let mut c = 0u128;
    for i in 0..4 {
        c += t[i] as u128 + 38 * t[i + 4] as u128;
        r[i] = c as u64;
        c >>= 64;
    }
    // c <= 38
    let mut c = c * 38;
    for x in r.iter_mut() {
        c += *x as u128;
        *x = c as u64;
        c >>= 64;
    }
    // a second carry leaves r below 38 * 38, so this addition cannot overflow
    r[0] = r[0].wrapping_add(38 * c as u64);
    r
}
/// canonical representative of a value below 2^256
#[inline(always)]
fn canon(a: &F) -> F {
    let mut r = [a[0], a[1], a[2], a[3] & (u64::MAX >> 1)];
    let mut c = 19 * (a[3] >> 63) as u128;
    for x in r.iter_mut() {
        c += *x as u128;
        *x = c as u64;
        c >>= 64;
    }
    // now r <= 2^255 + 18; subtract p if r >= p, that is if r + 19 >= 2^255
    let mut s = r;
    let mut c = 19u128;
    for x in s.iter_mut() {
        c += *x as u128;
        *x = c as u64;
        c >>= 64;
    }
    if s[3] >> 63 != 0 {
        s[3] &= u64::MAX >> 1;
        s
    } else {
        r
    }
}
#[inline(always)]
fn add_small(a: &F, n: u64) -> F {
    let mut r = *a;
    let mut c = n as u128;
    for x in r.iter_mut() {
        c += *x as u128;
        *x = c as u64;
        c >>= 64;
    }
    r
}

/// Some(answer), or None if the symbol loop did not finish (then the caller uses the stock check).
///
/// y is on the curve iff u/v is zero or a square, with u = y^2 - 1 and v = d y^2 + 1. v is never
/// zero because -1/d is not a square. u/v = uv / v^2, so the question is whether uv is a square,
/// and for a nonzero uv modulo the prime p that is the Jacobi symbol (uv | p) = 1.
fn curve_point_jacobi(d: &[u8; 32]) -> Option<bool> {
    let mut y = words(d);
    y[3] &= u64::MAX >> 1; // the sign bit is ignored, and y >= p is accepted, as in dalek
    let yy = canon(&mul(&y, &y));
    let u = add_small(&yy, 0); // y^2
    let u = if u == [0; 4] {
        [P[0] - 1, P[1], P[2], P[3]]
    } else {
        // y^2 - 1
        let mut r = u;
        for x in r.iter_mut() {
            let (v, b) = x.overflowing_sub(1);
            *x = v;
            if !b {
                break;
            }
        }
        r
    };
    let v = add_small(&canon(&mul(&D, &yy)), 1);
    let t = canon(&mul(&u, &v));
    if t == [0; 4] {
        return Some(u == [0; 4]);
    }
    jacobi(&t).map(|s| s == 1)
}

const M62: u64 = u64::MAX >> 2;
#[inline(always)]
fn to62(a: &F) -> [i64; 5] {
    [
        (a[0] & M62) as i64,
        ((a[0] >> 62 | a[1] << 2) & M62) as i64,
        ((a[1] >> 60 | a[2] << 4) & M62) as i64,
        ((a[2] >> 58 | a[3] << 6) & M62) as i64,
        (a[3] >> 56) as i64,
    ]
}
/// Jacobi symbol (x | p) for 0 < x < p, by the "posdivsteps" method of libsecp256k1
/// (Bernstein-Yang division steps with nonnegative numbers, 62 at a time).
#[inline(never)]
fn jacobi(x: &F) -> Option<i32> {
    let mut f = to62(&P);
    let mut g = to62(x);
    let mut eta: i64 = -1;
    let mut jac: u64 = 0;
    let mut len = 5usize;
    for _round in 0..25 {
        // 62 division steps on the low words
        let (mut u, mut v, mut q, mut r) = (1u64, 0u64, 0u64, 1u64);
        let mut f0 = f[0] as u64 | (f[1] as u64) << 62;
        let mut g0 = g[0] as u64 | (g[1] as u64) << 62;
        let mut i: i64 = 62;
        loop {
            let z = (g0 | (u64::MAX << i)).trailing_zeros();
            g0 >>= z;
            u <<= z;
            v <<= z;
            eta -= z as i64;
            i -= z as i64;
            // halving g flips the sign when f is 3 or 5 mod 8
            jac ^= z as u64 & ((f0 >> 1) ^ (f0 >> 2));
            if i == 0 {
                break;
            }
            let w;
            if eta < 0 {
                eta = -eta;
                // reciprocity
                jac ^= (f0 & g0) >> 1;
                std::mem::swap(&mut f0, &mut g0);
                std::mem::swap(&mut u, &mut q);
                std::mem::swap(&mut v, &mut r);
                let limit = (eta + 1).min(i);
                let m = (u64::MAX >> (64 - limit)) & 63;
                w = f0.wrapping_mul(g0).wrapping_mul(f0.wrapping_mul(f0).wrapping_sub(2)) & m;
            } else {
                let limit = (eta + 1).min(i);
                let m = (u64::MAX >> (64 - limit)) & 15;
                let inv = f0.wrapping_add((f0.wrapping_add(1) & 4) << 1);
                w = inv.wrapping_neg().wrapping_mul(g0) & m;
            }
            g0 = g0.wrapping_add(f0.wrapping_mul(w));
            q = q.wrapping_add(u.wrapping_mul(w));
            r = r.wrapping_add(v.wrapping_mul(w));
        }
        // f, g <- (u f + v g, q f + r g) / 2^62
        let (u, v, q, r) = (u as i128, v as i128, q as i128, r as i128);
        let mut cf = u * f[0] as i128 + v * g[0] as i128;
        let mut cg = q * f[0] as i128 + r * g[0] as i128;
        debug_assert!(cf as u64 & M62 == 0 && cg as u64 & M62 == 0);
        cf >>= 62;
        cg >>= 62;
        for k in 1..len {
            cf += u * f[k] as i128 + v * g[k] as i128;
            cg += q * f[k] as i128 + r * g[k] as i128;
            f[k - 1] = (cf as u64 & M62) as i64;
            g[k - 1] = (cg as u64 & M62) as i64;
            cf >>= 62;
            cg >>= 62;
        }
        f[len - 1] = cf as i64;
        g[len - 1] = cg as i64;
        if f[0] == 1 && f[1..len].iter().all(|x| *x == 0) {
            return Some(1 - 2 * (jac & 1) as i32);
        }
        if len > 2 && f[len - 1] == 0 && g[len - 1] == 0 {
            len -= 1;
        }
    }
    None
}

// ------------------------------------------------------------------ log lines
type Lc = Option<std::rc::Rc<std::cell::RefCell<solana_svm_log_collector::LogCollector>>>;
/// the short cut skips the `log` facade, so it is only taken while that target is silent
#[inline(always)]
pub fn log_fast() -> bool {
    on(LOGS)
        && !solana_svm_log_collector::log::log_enabled!(
            target: "solana_runtime::message_processor::stable_log",
            solana_svm_log_collector::log::Level::Debug
        )
}
/// RSX_CROSS bit 1: the same short cut, but only for the lines around a call
#[inline(always)]
pub fn line_fast() -> bool {
    (on(LOGS) || solana_sbpf::cross::on(solana_sbpf::cross::LOG))
        && !solana_svm_log_collector::log::log_enabled!(
            target: "solana_runtime::message_processor::stable_log",
            solana_svm_log_collector::log::Level::Debug
        )
}
/// LogCollector::log(parts.concat()), but the line is built once, at its final size, and not at
/// all when the size limit drops it. All parts are valid UTF-8.
pub fn log_parts(lc: &Lc, parts: &[&[u8]]) {
    let Some(lc) = lc.as_ref() else { return };
    let Ok(mut lc) = lc.try_borrow_mut() else { return };
    let len: usize = parts.iter().map(|p| p.len()).sum();
    if let Some(limit) = lc.bytes_limit {
        let written = lc.bytes_written.saturating_add(len);
        if written >= limit {
            if !lc.limit_warning {
                lc.limit_warning = true;
                lc.messages.push(String::from("Log truncated"));
            }
            return;
        }
        lc.bytes_written = written;
    }
    let mut v = Vec::with_capacity(len);
    for p in parts {
        v.extend_from_slice(p);
    }
    // SAFETY: every caller passes UTF-8 pieces.
    lc.messages.push(unsafe { String::from_utf8_unchecked(v) });
}
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Name {
    key: [u8; 32],
    len: u64, // 0 = empty
    text: [u8; 48],
}
/// 1024 sets of two
type Names = [[Name; 2]; 1024];
thread_local! {
    static NAMES: std::cell::UnsafeCell<Names> = const { std::cell::UnsafeCell::new([[Name { key: [0; 32], len: 0, text: [0; 48] }; 2]; 1024]) };
}
/// the remembered base58 text of `id`
#[inline(always)]
fn name<'n>(names: &'n mut Names, id: &Pubkey) -> &'n Name {
    let k = id.to_bytes();
    let s = &mut names[u16::from_le_bytes([k[0] ^ k[18], k[9]]) as usize & 1023];
    let way = if s[0].key == k && s[0].len != 0 {
        0
    } else if s[1].key == k && s[1].len != 0 {
        1
    } else {
        fill(s, id);
        0
    };
    &s[way]
}
#[cold]
#[inline(never)]
fn fill(s: &mut [Name; 2], id: &Pubkey) {
    let t = id.to_string();
    s[1] = s[0];
    s[0] = Name { key: id.to_bytes(), len: t.len() as u64, text: [0; 48] };
    s[0].text[..t.len()].copy_from_slice(t.as_bytes());
}
/// a log line that is built on the stack; pieces of a known size, at most 180 bytes together
pub struct Line {
    b: [std::mem::MaybeUninit<u8>; 256],
    n: usize,
}
impl Line {
    #[inline(always)]
    pub fn text<const N: usize>(&mut self, s: &[u8; N]) {
        debug_assert!(self.n + N <= 256);
        unsafe { self.b.as_mut_ptr().add(self.n).cast::<[u8; N]>().write_unaligned(*s) };
        self.n += N;
    }
    #[inline(always)]
    pub fn number(&mut self, mut v: u64) {
        let mut d = [0u8; 40];
        let mut i = 20;
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        // 20 bytes from the first digit on; only the digits count
        unsafe { self.b.as_mut_ptr().add(self.n).cast::<[u8; 20]>().write_unaligned(d.as_ptr().add(i).cast::<[u8; 20]>().read_unaligned()) };
        self.n += 20 - i;
    }
}
/// `LogCollector::log("Program <id><tail>")`
#[inline(always)]
pub fn program_line(lc: &Lc, id: &Pubkey, tail: impl FnOnce(&mut Line)) {
    let Some(lc) = lc.as_ref() else { return };
    let Ok(mut lc) = lc.try_borrow_mut() else { return };
    let mut line = Line { b: [const { std::mem::MaybeUninit::uninit() }; 256], n: 0 };
    line.text(b"Program ");
    NAMES.with(|n| {
        // SAFETY: thread local, and nothing below calls back into this function.
        let e = name(unsafe { &mut *n.get() }, id);
        let len = e.len as usize;
        line.text(&e.text);
        line.n = line.n - 48 + len;
    });
    tail(&mut line);
    push_line(&mut lc, &line);
}
#[inline(never)]
fn push_line(lc: &mut solana_svm_log_collector::LogCollector, line: &Line) {
    if lc.messages.capacity() == 0 {
        lc.messages.reserve(64);
    }
    if let Some(limit) = lc.bytes_limit {
        let written = lc.bytes_written.saturating_add(line.n);
        if written >= limit {
            if !lc.limit_warning {
                lc.limit_warning = true;
                lc.messages.push(String::from("Log truncated"));
            }
            return;
        }
        lc.bytes_written = written;
    }
    // SAFETY: the first `n` bytes are written, all of them ASCII
    lc.messages.push(unsafe { String::from_utf8_unchecked(std::slice::from_raw_parts(line.b.as_ptr().cast::<u8>(), line.n).to_vec()) });
}
/// "Program <id><rest>"; the base58 text of an id is an exact memo keyed by all 32 bytes
pub fn log_program(lc: &Lc, id: &Pubkey, rest: &[&[u8]]) {
    if lc.is_none() {
        return;
    }
    NAMES.with(|n| {
        // SAFETY: thread local, and nothing below calls back into this function.
        let e = name(unsafe { &mut *n.get() }, id);
        let mut parts: [&[u8]; 8] = [&[]; 8];
        parts[0] = b"Program ";
        parts[1] = &e.text[..e.len as usize];
        parts[2..2 + rest.len()].copy_from_slice(rest);
        log_parts(lc, &parts[..2 + rest.len()]);
    })
}
/// decimal digits
#[inline(always)]
pub fn dec(mut n: u64, b: &mut [u8; 20]) -> &[u8] {
    let mut i = 20;
    loop {
        i -= 1;
        b[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return &b[i..];
        }
    }
}

/// self test and micro-benchmark, called by the stand-alone test binary
pub fn selftest(n: u64) -> (u64, f64, f64) {
    let mut s = 0x1234_5678_9abc_def0u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    let mut fails = 0;
    let mut check = |d: [u8; 32]| {
        let a = bytes_are_curve_point(d);
        match curve_point_jacobi(&d) {
            Some(b) => assert_eq!(a, b, "{d:?}"),
            None => fails += 1,
        }
    };
    // edges: small y, y around p, both sign bits
    for i in 0..600u64 {
        for top in [0u8, 0x80] {
            let mut d = [0u8; 32];
            d[..8].copy_from_slice(&i.to_le_bytes());
            d[31] |= top;
            check(d);
            let mut e = [0xffu8; 32];
            e[..8].copy_from_slice(&(u64::MAX - i).to_le_bytes());
            e[31] = 0x7f | top;
            check(e);
            for bit in 0..255 {
                let mut e = [0u8; 32];
                e[bit / 8] |= 1 << (bit % 8);
                e[0] = e[0].wrapping_add(i as u8);
                e[31] |= top;
                check(e);
            }
        }
    }
    let mut v = Vec::new();
    for _ in 0..n {
        let d: [u8; 32] = unsafe { std::mem::transmute([next(), next(), next(), next()]) };
        check(d);
        if v.len() < 4096 {
            v.push(d);
        }
    }
    let t = |f: &dyn Fn(&[u8; 32]) -> bool| {
        let c = std::time::Instant::now();
        let mut k = 0u32;
        for _ in 0..8 {
            for d in &v {
                k += f(d) as u32;
            }
        }
        std::hint::black_box(k);
        c.elapsed().as_nanos() as f64 / (8 * v.len()) as f64
    };
    let a = t(&|d| bytes_are_curve_point(d));
    let b = t(&|d| curve_point_jacobi(d).unwrap_or(false));
    (fails, a, b)
}
/// addresses against the stock function
pub fn selftest_pda(n: u64) {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    for _ in 0..n {
        let k = (next() % 18) as usize;
        let data: Vec<Vec<u8>> = (0..k).map(|_| (0..next() % if next() % 50 == 0 { 34 } else { 33 }).map(|_| next() as u8).collect()).collect();
        let seeds: Vec<&[u8]> = data.iter().map(|v| &v[..]).collect();
        let id: [u8; 32] = unsafe { std::mem::transmute([next(), next(), next(), next()]) };
        let id = Pubkey::from(id);
        assert_eq!(create_program_address(&seeds, &id), Pubkey::create_program_address(&seeds, &id));
        if k < 16 && data.iter().all(|s| s.len() <= 32) {
            let mut pre = Preimage::new();
            seeds.iter().for_each(|s| pre.push(s));
            pre.finish(true, &id);
            for b in [255u8, 254, 1, 0] {
                let bb = [b];
                let mut s2 = seeds.clone();
                s2.push(&bb);
                let d = pre.digest_bump(b);
                assert_eq!(!is_curve_point(&d), Pubkey::create_program_address(&s2, &id).is_ok());
                if let Ok(x) = Pubkey::create_program_address(&s2, &id) {
                    assert_eq!(x.to_bytes(), d);
                }
            }
        }
    }
}
