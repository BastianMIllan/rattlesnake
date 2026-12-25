//! The reference with one planted mistake, chosen by the variable MUT: 1 to 24, as listed in
//! ../mutants.txt, or 0 for none. It shows which mistakes the cases find.
use common::{
    fips::*,
    keccak::{h, Shake},
};
/// SampleInBall; `strict` compares with < where the standard has ≤.
fn ball(ct: &[u8], strict: bool) -> Poly {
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
            if (j[0] as usize) < i || (!strict && j[0] as usize == i) {
                break;
            }
        }
        let j = j[0] as usize;
        c[i] = c[j];
        c[j] = if (hb >> (i + TAU - 256)) & 1 == 1 { -1 } else { 1 };
    }
    c
}
/// HintBitUnpack
fn hint(y: &[u8], m: u32) -> Option<Hint> {
    let mut hh = NO_HINT;
    let mut index = 0;
    let lim = if m == 11 { 79 } else { OMEGA };
    for i in 0..K {
        let e = y[OMEGA + i] as usize;
        if e < index {
            if m == 9 {
                continue;
            }
            return None;
        }
        if e > lim {
            if m != 10 {
                return None;
            }
        }
        let e = e.min(OMEGA);
        let first = index;
        while index < e {
            if index > first
                && ((y[index - 1] > y[index] && m != 5) || (y[index - 1] == y[index] && m != 6 && m != 5))
            {
                return None;
            }
            hh[i][y[index] as usize] = 1;
            index += 1
        }
    }
    if m != 7 {
        for i in index + (m == 8) as usize..OMEGA {
            if y[i] != 0 {
                return None;
            }
        }
    }
    Some(hh)
}
/// Decompose
fn dec(r: i64, m: u32) -> (i64, i64) {
    let rp = mod_q(r);
    let mut r0 = rp.rem_euclid(2 * GAMMA2);
    if r0 > GAMMA2 || (m == 15 && r0 == GAMMA2) {
        r0 -= 2 * GAMMA2
    }
    if rp - r0 == Q - 1 && m != 12 && !(m == 13 && rp == Q - 1) {
        (0, r0 - 1)
    } else {
        ((rp - r0) / (2 * GAMMA2), r0)
    }
}
/// UseHint
fn uh(hh: u8, r: i64, m: u32) -> i64 {
    let (r1, r0) = dec(r, m);
    if hh == 1 {
        if r0 > 0 || (m == 14 && r0 == 0) {
            if m == 16 {
                (r1 + 1) & 63
            } else if m == 17 && r1 == 42 {
                0
            } else {
                (r1 + 1) % STEPS
            }
        } else if m == 18 {
            (r1 - 1) & 63
        } else {
            (r1 - 1).rem_euclid(STEPS)
        }
    } else {
        r1 & 63
    }
}
fn main() {
    common::case::runner("mutant", |pk, ctx, msg, sig| {
        let m: u32 = std::env::var("MUT").unwrap().parse().unwrap();
        if pk.len() != PK || sig.len() != SIG || (ctx.len() > 255 && m != 19) {
            return 0;
        }
        let mut a = expand_a(&pk[..32]);
        if m == 20 || m == 21 {
            for r in 0..4 {
                for s in 0..4 {
                    let mut g = Shake::new(128);
                    g.absorb(&pk[..32]).absorb(&[s as u8, r as u8]);
                    let mut j = 0;
                    while j < 256 {
                        let mut b = [0u8; 3];
                        g.squeeze(&mut b);
                        let c = b[0] as i64 | (b[1] as i64) << 8 | ((b[2] & 127) as i64) << 16;
                        if c < Q - (m == 21) as i64 || (m == 20 && c == Q) {
                            a[r][s][j] = c % Q;
                            j += 1
                        }
                    }
                }
            }
        }
        let p = PublicKey::with_a(pk, a);
        let z: Vec4 =
            core::array::from_fn(|i| unpack(&sig[32 + 576 * i..608 + 576 * i], 18).map(|v| GAMMA1 - v));
        let Some(hh) = hint(&sig[2336..], m) else { return 0 };
        let mu = mu(&p.tr, &[&[0, ctx.len() as u8], ctx, msg]);
        let w = p.w_approx(&z, &ball(&sig[..32], m == 22));
        let w1: Vec4 = core::array::from_fn(|i| core::array::from_fn(|n| uh(hh[i][n], w[i][n], m)));
        let mut ct = [0; 32];
        h(&[&mu, &encode_w1(&w1)], &mut ct);
        let ok = |c: i64, i: usize| match m {
            1 => c.abs() <= BOUND,
            2 => c.abs() < BOUND - 1,
            3 => true,
            4 => c < BOUND,
            24 => c.abs() < BOUND || i == 1023,
            _ => c.abs() < BOUND,
        };
        let norm = z.iter().flatten().enumerate().all(|(i, &c)| ok(c, i));
        (norm && if m == 23 { ct[..31] == sig[..31] } else { ct == sig[..32] }) as u8
    })
}
