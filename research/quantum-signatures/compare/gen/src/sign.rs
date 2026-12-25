//! Keys and signatures. An ordinary signer (FIPS 204, Algorithms 6 and 7) with switches that leave
//! out single rejection rules, and signatures made without a secret key, for public keys with
//! t1 = 0 or with a small t1·2^d mod q. For those keys, any z and any hint can be made right. Such
//! keys are well-formed for a verifier: it has to accept these signatures.
use common::{
    fips::*,
    keccak::{h, Shake},
};

/// splitmix64, so that a seed gives the same cases on every machine. Not for real keys.
#[derive(Clone)]
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        ((self.next() as u128 * n as u128) >> 64) as u64
    }
    pub fn us(&mut self, n: usize) -> usize {
        self.below(n as u64) as usize
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
}
/// A public key, and NTT(s1), NTT(s2), NTT(t0).
#[derive(Clone)]
pub struct Key {
    pub p: PublicKey,
    pub s1h: Vec4,
    pub s2h: Vec4,
    pub t0h: Vec4,
}
impl Key {
    /// Algorithm 6.
    pub fn new(xi: &[u8]) -> Key {
        let mut b = [0; 128];
        h(&[xi, &[4, 4]], &mut b);
        let (rho, rhop) = (&b[..32], &b[32..96]);
        let a = expand_a(rho);
        let bounded = |n: u16| {
            let mut g = Shake::new(256);
            g.absorb(rhop).absorb(&n.to_le_bytes());
            let mut p = ZERO;
            let mut j = 0;
            while j < 256 {
                let mut z = [0];
                g.squeeze(&mut z);
                for v in [z[0] & 15, z[0] >> 4] {
                    if v < 15 && j < 256 {
                        p[j] = 2 - (v % 5) as i64;
                        j += 1
                    }
                }
            }
            p
        };
        let s1: Vec4 = core::array::from_fn(|i| bounded(i as u16));
        let s2: Vec4 = core::array::from_fn(|i| bounded(4 + i as u16));
        let mut p = PublicKey { bytes: vec![], a, tr: [0; 64], t1h: ZERO_VEC, t1: ZERO_VEC };
        let as1 = p.az(&s1);
        let (mut t1, mut t0) = (ZERO_VEC, ZERO_VEC);
        for i in 0..4 {
            for n in 0..256 {
                let t = mod_q(as1[i][n] + s2[i][n]);
                let mut l = t % 8192;
                if l > 4096 {
                    l -= 8192
                }
                t0[i][n] = l;
                t1[i][n] = (t - l) >> 13;
            }
        }
        p = PublicKey::with_a(&PublicKey::encode(rho, &t1), p.a);
        Key { p, s1h: s1.map(|x| ntt(&x)), s2h: s2.map(|x| ntt(&x)), t0h: t0.map(|x| ntt(&x)) }
    }
}
fn norm(v: &Vec4) -> i64 {
    v.iter().flatten().map(|&c| centred(c).abs()).max().unwrap()
}
/// The signer's rule for ‖z‖∞: the standard's, none, or exactly this norm.
#[derive(Clone, Copy, PartialEq)]
pub enum ZRule {
    Rule,
    Off,
    Exactly(i64),
}
/// Algorithm 7, for the message representative of tr ‖ `prefix`. `r0`: whether to ask for
/// ‖r0‖∞ < γ2 − β and ‖ct0‖∞ < γ2.
pub fn sign(k: &Key, prefix: &[&[u8]], rnd: &mut Rng, zr: ZRule, r0: bool) -> Option<Vec<u8>> {
    let mu = mu(&k.p.tr, prefix);
    let rpp = rnd.bytes(64);
    let mut kappa = 0u16;
    loop {
        if kappa > 65000 {
            return None;
        }
        let y: Vec4 = core::array::from_fn(|r| {
            let mut v = vec![0; 576];
            h(&[&rpp, &(kappa + r as u16).to_le_bytes()], &mut v);
            unpack(&v, 18).map(|x| GAMMA1 - x)
        });
        kappa += 4;
        let w = k.p.az(&y);
        let w1 = w.map(|p| p.map(|r| decompose(r).0));
        let mut ct = [0; 32];
        h(&[&mu, &encode_w1(&w1)], &mut ct);
        let ch = ntt(&sample_in_ball(&ct));
        let cs = |v: &Vec4| -> Vec4 { core::array::from_fn(|i| intt(&mul(&ch, &v[i])).map(centred)) };
        let cs1 = cs(&k.s1h);
        let z: Vec4 = core::array::from_fn(|i| core::array::from_fn(|n| y[i][n] + cs1[i][n]));
        let nz = norm(&z);
        if match zr {
            ZRule::Rule => nz >= BOUND,
            ZRule::Off => false,
            ZRule::Exactly(e) => nz != e,
        } {
            continue;
        }
        if z.iter().flatten().any(|&c| c > GAMMA1 || c < 1 - GAMMA1) {
            continue;
        }
        let cs2 = cs(&k.s2h);
        let ct0 = cs(&k.t0h);
        if r0 {
            if (0..4).any(|i| (0..256).any(|n| decompose(w[i][n] - cs2[i][n]).1.abs() >= GAMMA2 - BETA))
                || norm(&ct0) >= GAMMA2
            {
                continue;
            }
        }
        let hh: Hint = core::array::from_fn(|i| {
            core::array::from_fn(|n| {
                let r = w[i][n] - cs2[i][n] + ct0[i][n];
                (decompose(r).0 != decompose(r - ct0[i][n]).0) as u8
            })
        });
        let Some(y) = hint_pack(&hh) else { continue };
        let mut s = ct.to_vec();
        encode_z(&z, &mut s);
        s.extend(y);
        return Some(s);
    }
}
/// c̃ = H(μ ‖ w1Encode(w1), 32).
pub fn finish(mu: &[u8; 64], w1: &Vec4) -> [u8; 32] {
    let mut ct = [0; 32];
    h(&[mu, &encode_w1(w1)], &mut ct);
    ct
}
/// UseHint for every coefficient.
pub fn w1_of(w: &Vec4, hh: &Hint) -> Vec4 {
    core::array::from_fn(|i| core::array::from_fn(|n| use_hint(hh[i][n], w[i][n])))
}
/// Algorithm 26, for a hint that is already in bytes, right or wrong.
pub fn sig_of(ct: &[u8], z: &Vec4, hb: &[u8]) -> Vec<u8> {
    let mut s = ct.to_vec();
    encode_z(z, &mut s);
    s.extend(hb);
    s
}
/// A signature for a key with t1 = 0. There w′approx = A z whatever the challenge is, so c̃ can be
/// computed last, for any z and any hint. `hb` are the hint's bytes, and `lenient` is the hint
/// that a decoder without the broken rule reads from them: c̃ is then right for that decoder, and
/// the broken rule is the only reason to refuse.
pub fn forge0(p: &PublicKey, prefix: &[&[u8]], z: &Vec4, lenient: &Hint, hb: &[u8]) -> Vec<u8> {
    sig_of(&finish(&mu(&p.tr, prefix), &w1_of(&p.az(z), lenient)), z, hb)
}
/// A signature for a key with a small t1·2^d mod q (every coefficient of t1 near 0 or 1023):
/// take w1 = HighBits(A z), then repair the difference with hints. None if that fails for this z.
pub fn forge_small(p: &PublicKey, prefix: &[&[u8]], z: &Vec4) -> Option<Vec<u8>> {
    let mu = mu(&p.tr, prefix);
    let t = p.az(z).map(|q| q.map(|r| decompose(r).0));
    let ct = finish(&mu, &t);
    let w = p.w_approx(z, &sample_in_ball(&ct));
    let mut hh = NO_HINT;
    for i in 0..4 {
        for n in 0..256 {
            if use_hint(0, w[i][n]) != t[i][n] {
                if use_hint(1, w[i][n]) != t[i][n] {
                    return None;
                }
                hh[i][n] = 1
            }
        }
    }
    Some(sig_of(&ct, z, &hint_pack(&hh)?))
}
/// Any z with ‖z‖∞ < γ1 − β.
pub fn rand_z(r: &mut Rng) -> Vec4 {
    core::array::from_fn(|_| core::array::from_fn(|_| r.range(1 - BOUND, BOUND - 1)))
}
/// A hint with `n` ones.
pub fn rand_hint(r: &mut Rng, n: usize) -> Hint {
    let mut hh = NO_HINT;
    let mut k = 0;
    while k < n {
        let (i, j) = (r.us(4), r.us(256));
        if hh[i][j] == 0 {
            hh[i][j] = 1;
            k += 1
        }
    }
    hh
}
/// Changes one coefficient of z so that coefficient `m` of row `i` of A z becomes `target`.
/// `an` is the matrix in normal form, and `w` is A z.
pub fn aim(an: &[Vec4; 4], w: &Vec4, z: &mut Vec4, i: usize, m: usize, target: i64, r: &mut Rng) -> bool {
    let d = mod_q(target - w[i][m]);
    for _ in 0..4000 {
        let (j, s) = (r.us(4), r.us(256));
        let a = if m >= s { an[i][j][m - s] } else { mod_q(-an[i][j][m + 256 - s]) };
        if a == 0 {
            continue;
        }
        let v = z[j][s] + centred(d * pow(a, Q - 2) % Q);
        if v.abs() < BOUND {
            z[j][s] = v;
            return true;
        }
    }
    false
}
