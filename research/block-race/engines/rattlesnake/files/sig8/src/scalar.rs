//! Per-lane scalar work: k = SHA-512(R || A || M) mod L, the S < L test, signed fixed-window digits.
use curve25519_dalek::scalar::Scalar;
use sha2::{Digest, Sha512};

/// L = 2^252 + 27742317777372353535851937790883648493 as little-endian words
pub const L_WORDS: [u64; 4] = [0x5812631a5cf5d3ed, 0x14def9dea2f79cd6, 0, 0x1000000000000000];

#[inline(always)]
pub fn words(b: &[u8]) -> [u64; 4] {
    core::array::from_fn(|i| u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap()))
}

/// x < L as 256-bit integers. Equal to `Scalar::from_canonical_bytes(x).is_some()` (high bit unset and
/// x == x mod L): L < 2^253, so x < L already implies the high bit is clear.
#[inline(always)]
pub fn lt_l(x: &[u64; 4]) -> bool {
    for i in (0..4).rev() {
        if x[i] != L_WORDS[i] {
            return x[i] < L_WORDS[i];
        }
    }
    false
}

/// Signed radix-2^W digits d_i in [-2^(W-1), 2^(W-1)), x = sum d_i 2^(W i). N*W must exceed the bit
/// length of x by at least one (the last carry is then zero, asserted in debug builds).
#[inline(always)]
pub fn recode<const W: usize, const N: usize>(x: &[u64; 4]) -> [i8; N] {
    let mut out = [0i8; N];
    let mut carry = 0i64;
    for (i, o) in out.iter_mut().enumerate() {
        let bit = i * W;
        let (wi, sh) = (bit / 64, bit % 64);
        let mut v = x[wi] >> sh;
        if sh + W > 64 && wi + 1 < 4 {
            v |= x[wi + 1] << (64 - sh);
        }
        let v = (v & ((1u64 << W) - 1)) as i64 + carry;
        carry = (v + (1 << (W - 1))) >> W;
        *o = (v - (carry << W)) as i8;
    }
    debug_assert_eq!(carry, 0);
    out
}

// ---- 256-bit helpers for the half-size decomposition ----
fn nbits(x: &[u64; 4]) -> u32 {
    for i in (0..4).rev() {
        if x[i] != 0 {
            return 64 * i as u32 + 64 - x[i].leading_zeros();
        }
    }
    0
}
fn ge(a: &[u64; 4], b: &[u64; 4]) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    true
}
fn sub(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut r = [0u64; 4];
    let mut borrow = 0u64;
    for i in 0..4 {
        let (d, b1) = a[i].overflowing_sub(b[i]);
        let (d, b2) = d.overflowing_sub(borrow);
        r[i] = d;
        borrow = (b1 | b2) as u64;
    }
    debug_assert_eq!(borrow, 0);
    r
}
/// x << s, s < 256, caller guarantees no bits leave 256
fn shl(x: &[u64; 4], s: u32) -> [u64; 4] {
    let (w, b) = ((s / 64) as usize, s % 64);
    let mut r = [0u64; 4];
    for i in (w..4).rev() {
        r[i] = x[i - w] << b;
        if b != 0 && i > w {
            r[i] |= x[i - w - 1] >> (64 - b);
        }
    }
    r
}
/// (a / b, a % b) for b != 0 with a quotient below 2^127 (caller's bound; None otherwise)
fn divrem(a: &[u64; 4], b: &[u64; 4]) -> Option<(u128, [u64; 4])> {
    let (la, lb) = (nbits(a), nbits(b));
    let mut r = *a;
    if la < lb {
        return Some((0, r));
    }
    if la - lb >= 127 {
        return None;
    }
    let mut q = 0u128;
    for s in (0..=la - lb).rev() {
        let t = shl(b, s);
        if ge(&r, &t) {
            r = sub(&r, &t);
            q |= 1u128 << s;
        }
    }
    Some((q, r))
}
/// b * c (c < 2^127), None if it does not fit in 256 bits
fn mul_u128(b: &[u64; 4], c: u128) -> Option<[u64; 4]> {
    let (c0, c1) = (c as u64 as u128, (c >> 64) as u64 as u128);
    let mut r = [0u64; 5];
    for (j, cj) in [c0, c1].into_iter().enumerate() {
        let mut carry = 0u128;
        for i in 0..4 {
            if i + j > 4 {
                break;
            }
            let t = b[i] as u128 * cj + r[i + j] as u128 + carry;
            r[i + j] = t as u64;
            carry = t >> 64;
        }
        if j == 0 {
            r[4] = r[4].checked_add(carry as u64)?;
        } else if carry != 0 {
            return None;
        }
    }
    if r[4] != 0 {
        return None;
    }
    Some([r[0], r[1], r[2], r[3]])
}

/// 8L as little-endian words
pub const L8_WORDS: [u64; 4] = [0xc09318d2e7ae9f68, 0xa6f7cef517bce6b2, 0, 0x8000000000000000];

/// Half-size decomposition (lattice reduction by a partial extended Euclid on (8L, h)):
/// returns (rho, tau) with rho == tau*h (mod 8L), 0 <= rho < 2^133, tau odd, 0 < |tau| < 2^127,
/// as (rho words, tau negative, |tau|); None in the rare cases where no such pair is found here.
/// Every remainder r_k of the Euclid sequence satisfies r_k == t_k h (mod 8L); the walk stops at the
/// first r_k < 2^128; while r_(k-1) >= 2^128, |t_k| <= 8L / r_(k-1) < 2^127 (|t_k| r_(k-1) <= 8L).
pub fn heea(h: &[u64; 4]) -> Option<([u64; 4], bool, u128)> {
    let small = |x: &[u64; 4]| x[2] == 0 && x[3] == 0;
    let (mut r0, mut r1) = (L8_WORDS, *h);
    let (mut t0, mut t1): (i128, i128) = (0, 1);
    while !small(&r1) {
        let (q, r2) = divrem(&r0, &r1)?;
        let t2 = t0.checked_sub(i128::try_from(q).ok()?.checked_mul(t1)?)?;
        (r0, r1, t0, t1) = (r1, r2, t1, t2);
    }
    if t1 & 1 != 0 {
        return Some((r1, t1 < 0, t1.unsigned_abs()));
    }
    // t1 even, so t0 is odd (consecutive t are coprime) and every t0 - c t1 is odd:
    // take the least c >= 0 with r0 - c r1 < 2^133 (c <= the next quotient, so rho >= 0)
    if r1 == [0; 4] {
        return None;
    }
    let lim = [0u64, 0, 1 << 5, 0];
    let c: u128 = if !ge(&r0, &lim) { 0 } else { divrem(&sub(&r0, &lim), &r1)?.0 + 1 };
    let rho = sub(&r0, &mul_u128(&r1, c)?);
    let tau = t0.checked_sub(i128::try_from(c).ok()?.checked_mul(t1)?)?;
    if !ge(&lim, &rho) || tau.unsigned_abs() >= 1u128 << 127 {
        return None;
    }
    Some((rho, tau < 0, tau.unsigned_abs()))
}

/// What one signature needs on the 4-lane (split) path: lanes R, A, B, 2^128 B with
/// [tau]R + [rho]A + [u0]B + [u1](2^128 B) == O,  u = -tau S mod L = u0 + 2^128 u1.
#[derive(Clone, Copy)]
pub struct Prep4 {
    pub r: [u64; 4],
    pub a: [u64; 4],
    /// S < L and the y of R is canonical (below p)
    pub ok: bool,
    /// signed 5-bit digits (27 windows) for the lanes R, A, B, 2^128 B
    pub d: [[i8; 27]; 4],
}

/// None when the decomposition is not found (the caller then uses the one-lane path).
pub fn prep4(sig: &[u8; 64], key: &[u8; 32], msg: &[u8]) -> Option<Prep4> {
    let s = words(&sig[32..]);
    let r = words(&sig[..32]);
    let s_ok = lt_l(&s);
    let mut hh = Sha512::new();
    hh.update(&sig[..32]);
    hh.update(key);
    hh.update(msg);
    let h: [u8; 64] = hh.finalize().into();
    let k = Scalar::from_bytes_mod_order_wide(&h);
    let (rho, tau_neg, tau) = heea(&words(&k.to_bytes()))?;
    // y of R below p: the low 255 bits are not in [p, 2^255)
    let r_canon = !(r[3] & 0x7fff_ffff_ffff_ffff == 0x7fff_ffff_ffff_ffff && r[2] == u64::MAX && r[1] == u64::MAX && r[0] >= 0xffff_ffff_ffff_ffed);
    let mut tb = [0u8; 32];
    tb[..16].copy_from_slice(&tau.to_le_bytes());
    let ts = Scalar::from_bytes_mod_order(tb) * Scalar::from_bytes_mod_order(if s_ok { sig[32..].try_into().unwrap() } else { [0; 32] });
    let u = words(&(if tau_neg { ts } else { -ts }).to_bytes());
    let mut d = [[0i8; 27]; 4];
    d[0] = recode::<5, 27>(&[tau as u64, (tau >> 64) as u64, 0, 0]);
    if tau_neg {
        for x in d[0].iter_mut() {
            *x = -*x;
        }
    }
    d[1] = recode::<5, 27>(&rho);
    d[2] = recode::<5, 27>(&[u[0], u[1], 0, 0]);
    d[3] = recode::<5, 27>(&[u[2], u[3], 0, 0]);
    Some(Prep4 { r, a: words(key), ok: s_ok && r_canon, d })
}

/// Everything one lane needs.
#[derive(Clone, Copy)]
pub struct Prep {
    /// key bytes as words
    pub a: [u64; 4],
    /// R bytes as words
    pub r: [u64; 4],
    /// S < L
    pub s_ok: bool,
    /// digits of -k (k < L < 2^253: 51 digits of 5 bits, |d| <= 16)
    pub da: [i8; 51],
    /// digits of S (S < L: 32 digits of 8 bits, |d| <= 128); zero when S >= L
    pub db: [i8; 32],
}

#[inline]
pub fn prep(sig: &[u8; 64], key: &[u8; 32], msg: &[u8]) -> Prep {
    let s = words(&sig[32..]);
    let s_ok = lt_l(&s);
    let mut hh = Sha512::new();
    hh.update(&sig[..32]);
    hh.update(key);
    hh.update(msg);
    let h: [u8; 64] = hh.finalize().into();
    let k = Scalar::from_bytes_mod_order_wide(&h).to_bytes();
    let mut da = recode::<5, 51>(&words(&k));
    for d in da.iter_mut() {
        *d = -*d;
    }
    let db = if s_ok { recode::<8, 32>(&s) } else { [0; 32] };
    Prep { a: words(key), r: words(&sig[..32]), s_ok, da, db }
}
