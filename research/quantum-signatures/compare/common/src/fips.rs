//! The reference. Names and algorithm numbers are those of FIPS 204; vectors and matrices are
//! arrays of polynomials, polynomials are arrays of 256 integers.
use crate::keccak::{h, Shake};

// ML-DSA-44's parameters (FIPS 204, Tables 1 and 2).
pub const Q: i64 = 8380417;
pub const N: usize = 256;
pub const K: usize = 4;
pub const L: usize = 4;
pub const D: u32 = 13;
pub const TAU: usize = 39;
pub const BETA: i64 = 78;
pub const OMEGA: usize = 80;
pub const GAMMA1: i64 = 1 << 17;
pub const GAMMA2: i64 = 95232;
pub const PK: usize = 1312;
pub const SIG: usize = 2420;
/// Verification asks for ‖z‖∞ < γ1 - β.
pub const BOUND: i64 = GAMMA1 - BETA;
/// The number of values of HighBits: (q - 1) / 2γ2 = 44.
pub const STEPS: i64 = (Q - 1) / (2 * GAMMA2);

pub type Poly = [i64; N];
pub type Vec4 = [Poly; 4];
pub type Hint = [[u8; N]; K];

pub const ZERO: Poly = [0; N];
pub const ZERO_VEC: Vec4 = [ZERO; 4];
pub const NO_HINT: Hint = [[0; N]; K];

pub fn mod_q(x: i64) -> i64 {
    x.rem_euclid(Q)
}
/// mod±: in (-q/2, q/2].
pub fn centred(x: i64) -> i64 {
    let r = mod_q(x);
    if r > Q / 2 {
        r - Q
    } else {
        r
    }
}
pub fn pow(mut b: i64, mut e: i64) -> i64 {
    let mut r = 1;
    b = mod_q(b);
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % Q
        }
        b = b * b % Q;
        e >>= 1
    }
    r
}
/// Appendix B: ζ^BitRev8(k).
pub fn zetas() -> &'static [i64; 256] {
    static Z: std::sync::OnceLock<[i64; 256]> = std::sync::OnceLock::new();
    Z.get_or_init(|| core::array::from_fn(|k| pow(1753, (k as u8).reverse_bits() as i64)))
}
/// Algorithm 41.
pub fn ntt(w: &Poly) -> Poly {
    let z = zetas();
    let mut w = w.map(mod_q);
    let mut m = 0;
    let mut len = 128;
    while len >= 1 {
        let mut st = 0;
        while st < 256 {
            m += 1;
            let zt = z[m];
            for j in st..st + len {
                let t = zt * w[j + len] % Q;
                w[j + len] = (w[j] - t + Q) % Q;
                w[j] = (w[j] + t) % Q;
            }
            st += 2 * len;
        }
        len /= 2;
    }
    w
}
/// Algorithm 42.
pub fn intt(w: &Poly) -> Poly {
    let z = zetas();
    let mut w = *w;
    let mut m = 256;
    let mut len = 1;
    while len < 256 {
        let mut st = 0;
        while st < 256 {
            m -= 1;
            let zt = Q - z[m];
            for j in st..st + len {
                let t = w[j];
                w[j] = (t + w[j + len]) % Q;
                w[j + len] = zt * ((t - w[j + len] + Q) % Q) % Q;
            }
            st += 2 * len;
        }
        len *= 2;
    }
    w.map(|x| x * 8347681 % Q)
}
/// Algorithm 30, also reports the 23-bit candidates it saw.
pub fn rej_ntt_poly(rho: &[u8], s: u8, r: u8, mut see: impl FnMut(i64)) -> Poly {
    let mut g = Shake::new(128);
    g.absorb(rho).absorb(&[s, r]);
    let mut a = ZERO;
    let mut j = 0;
    while j < 256 {
        let mut b = [0u8; 3];
        g.squeeze(&mut b);
        let c = b[0] as i64 | (b[1] as i64) << 8 | ((b[2] & 127) as i64) << 16;
        see(c);
        if c < Q {
            a[j] = c;
            j += 1
        }
    }
    a
}
/// Algorithm 32.
pub fn expand_a(rho: &[u8]) -> [Vec4; 4] {
    core::array::from_fn(|r| core::array::from_fn(|s| rej_ntt_poly(rho, s as u8, r as u8, |_| ())))
}
/// Algorithm 29.
pub fn sample_in_ball(ct: &[u8]) -> Poly {
    let mut g = Shake::new(256);
    g.absorb(ct);
    let mut s = [0u8; 8];
    g.squeeze(&mut s);
    let hb = u64::from_le_bytes(s);
    let mut c = ZERO;
    for i in 256 - TAU..256 {
        let mut j = [0u8];
        loop {
            g.squeeze(&mut j);
            if j[0] as usize <= i {
                break;
            }
        }
        let j = j[0] as usize;
        c[i] = c[j];
        c[j] = if (hb >> (i + TAU - 256)) & 1 == 1 { -1 } else { 1 };
    }
    c
}
/// Integers of `bits` bits each, packed as in Algorithms 16 and 17.
pub fn pack(vals: impl Iterator<Item = u32>, bits: u32, out: &mut Vec<u8>) {
    let (mut acc, mut n) = (0u64, 0);
    for v in vals {
        acc |= (v as u64) << n;
        n += bits;
        while n >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            n -= 8
        }
    }
    assert!(n == 0);
}
/// 256 integers of `bits` bits each, as in Algorithms 18 and 19.
pub fn unpack(d: &[u8], bits: u32) -> Poly {
    let mut p = ZERO;
    for (i, c) in p.iter_mut().enumerate() {
        let mut v = 0;
        for b in 0..bits as usize {
            let k = i * bits as usize + b;
            v |= ((d[k / 8] >> (k % 8) & 1) as i64) << b
        }
        *c = v
    }
    p
}
/// Algorithm 21.
pub fn hint_unpack(y: &[u8]) -> Option<Hint> {
    let mut hh = NO_HINT;
    let mut index = 0;
    for i in 0..K {
        let e = y[OMEGA + i] as usize;
        if e < index || e > OMEGA {
            return None;
        }
        let first = index;
        while index < e {
            if index > first && y[index - 1] >= y[index] {
                return None;
            }
            hh[i][y[index] as usize] = 1;
            index += 1
        }
    }
    for i in index..OMEGA {
        if y[i] != 0 {
            return None;
        }
    }
    Some(hh)
}
/// Algorithm 20.
pub fn hint_pack(hh: &Hint) -> Option<[u8; 84]> {
    let mut y = [0; 84];
    let mut index = 0;
    for i in 0..K {
        for j in 0..N {
            if hh[i][j] != 0 {
                if index >= OMEGA {
                    return None;
                }
                y[index] = j as u8;
                index += 1
            }
        }
        y[OMEGA + i] = index as u8
    }
    Some(y)
}
/// Algorithm 36.
pub fn decompose(r: i64) -> (i64, i64) {
    let rp = mod_q(r);
    let mut r0 = rp.rem_euclid(2 * GAMMA2);
    if r0 > GAMMA2 {
        r0 -= 2 * GAMMA2
    }
    if rp - r0 == Q - 1 {
        (0, r0 - 1)
    } else {
        ((rp - r0) / (2 * GAMMA2), r0)
    }
}
/// Algorithm 40.
pub fn use_hint(hh: u8, r: i64) -> i64 {
    let (r1, r0) = decompose(r);
    if hh == 1 && r0 > 0 {
        (r1 + 1) % STEPS
    } else if hh == 1 {
        (r1 - 1).rem_euclid(STEPS)
    } else {
        r1
    }
}
/// The z part of Algorithm 26.
pub fn encode_z(z: &Vec4, out: &mut Vec<u8>) {
    for p in z {
        pack(
            p.iter().map(|&c| {
                assert!((-GAMMA1 + 1..=GAMMA1).contains(&c));
                (GAMMA1 - c) as u32
            }),
            18,
            out,
        )
    }
}
/// Algorithm 28.
pub fn encode_w1(w1: &Vec4) -> Vec<u8> {
    let mut o = Vec::new();
    for p in w1 {
        pack(p.iter().map(|&c| c as u32), 6, &mut o)
    }
    o
}
pub fn mul(a: &Poly, b: &Poly) -> Poly {
    core::array::from_fn(|i| a[i] * b[i] % Q)
}

/// A public key, read (Algorithm 23) and expanded.
#[derive(Clone)]
pub struct PublicKey {
    pub bytes: Vec<u8>,
    pub a: [Vec4; 4],
    pub tr: [u8; 64],
    /// NTT(t1·2^d)
    pub t1h: Vec4,
    pub t1: Vec4,
}
impl PublicKey {
    pub fn new(pk: &[u8]) -> Self {
        Self::with_a(pk, expand_a(&pk[..32]))
    }
    /// The key `pk`, when its matrix (in NTT form) is known already.
    pub fn with_a(pk: &[u8], a: [Vec4; 4]) -> Self {
        let t1: Vec4 = core::array::from_fn(|i| unpack(&pk[32 + 320 * i..352 + 320 * i], 10));
        let mut tr = [0; 64];
        h(&[pk], &mut tr);
        PublicKey {
            bytes: pk.to_vec(),
            a,
            tr,
            t1h: core::array::from_fn(|i| ntt(&t1[i].map(|c| c << D))),
            t1,
        }
    }
    /// Algorithm 22.
    pub fn encode(rho: &[u8], t1: &Vec4) -> Vec<u8> {
        let mut o = rho.to_vec();
        for p in t1 {
            pack(p.iter().map(|&c| c as u32), 10, &mut o)
        }
        o
    }
    /// A z, in normal form.
    pub fn az(&self, z: &Vec4) -> Vec4 {
        let zh = z.map(|p| ntt(&p));
        core::array::from_fn(|i| {
            let mut s = ZERO;
            for j in 0..L {
                let m = mul(&self.a[i][j], &zh[j]);
                for n in 0..N {
                    s[n] += m[n]
                }
            }
            intt(&s.map(|x| x % Q))
        })
    }
    /// w′approx = NTT⁻¹(Â ∘ NTT(z) − NTT(c) ∘ NTT(t1·2^d)), Algorithm 8, line 9.
    pub fn w_approx(&self, z: &Vec4, c: &Poly) -> Vec4 {
        let zh = z.map(|p| ntt(&p));
        let ch = ntt(c);
        core::array::from_fn(|i| {
            let mut s = ZERO;
            for j in 0..L {
                let m = mul(&self.a[i][j], &zh[j]);
                for n in 0..N {
                    s[n] += m[n]
                }
            }
            let m = mul(&ch, &self.t1h[i]);
            for n in 0..N {
                s[n] = mod_q(s[n] - m[n])
            }
            intt(&s)
        })
    }
}
/// What verification computed on the way: z, the hint and w′approx. The counts of borders use it.
pub struct Seen {
    pub z: Vec4,
    pub h: Hint,
    pub w: Vec4,
}
/// μ = H(tr ‖ M′, 64), for an M′ given in parts.
pub fn mu(tr: &[u8; 64], parts: &[&[u8]]) -> [u8; 64] {
    let mut m = [0; 64];
    let mut v: Vec<&[u8]> = vec![tr];
    v.extend(parts);
    h(&v, &mut m);
    m
}
/// Algorithms 3 and 8. A context of more than 255 bytes (⊥ in Algorithm 3) and a signature of a
/// wrong length count as false.
pub fn verify(pk: &PublicKey, ctx: &[u8], msg: &[u8], sig: &[u8]) -> (bool, Option<Seen>) {
    if ctx.len() > 255 || sig.len() != SIG {
        return (false, None);
    }
    let z: Vec4 = core::array::from_fn(|i| unpack(&sig[32 + 576 * i..608 + 576 * i], 18).map(|v| GAMMA1 - v));
    let Some(hh) = hint_unpack(&sig[32 + 2304..]) else { return (false, None) };
    let mu = mu(&pk.tr, &[&[0, ctx.len() as u8], ctx, msg]);
    let w = pk.w_approx(&z, &sample_in_ball(&sig[..32]));
    let w1: Vec4 = core::array::from_fn(|i| core::array::from_fn(|n| use_hint(hh[i][n], w[i][n])));
    let mut ct = [0; 32];
    h(&[&mu, &encode_w1(&w1)], &mut ct);
    let norm = z.iter().flatten().all(|c| c.abs() < BOUND);
    (norm && ct == sig[..32], Some(Seen { z, h: hh, w }))
}
pub fn verify_bytes(pk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    pk.len() == PK && verify(&PublicKey::new(pk), ctx, msg, sig).0
}
