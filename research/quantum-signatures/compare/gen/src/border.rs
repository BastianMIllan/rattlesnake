//! The border cases. Where it is possible, a case that has to be refused is right except for the
//! one rule that its family names: its c̃ is what a verifier without that rule computes.
use crate::sign::*;
use common::{case::Case, fips::*};

/// The families of cases. 1 and 2 are the official vectors, 10 to 63 the border cases, 70 to 77 the
/// random cases. g1, g2 and b are γ1, γ2 and β.
pub const FAMS: &[(u16, &str)] = &[
    (1, "NIST ACVP sigVer FIPS204, external/pure"),
    (2, "Wycheproof mldsa_44_verify"),
    (10, "z: largest coefficient +-(g1-b-1), every position"),
    (11, "z: largest coefficient +-(g1-b), every position"),
    (12, "z: g1 (code 0), 1-g1 (code 2^18-1), g1-b+1, every position"),
    (13, "z: signer without the z rule, norm exactly g1-b-1"),
    (14, "z: signer without the z rule, norm exactly g1-b"),
    (15, "z: every allowed value of a coefficient"),
    (20, "hints: 0, 1, 79, 80, all in one row, index 0 and 255, rows that fall"),
    (21, "hints: out of order"),
    (22, "hints: double index"),
    (23, "hints: 81 and more"),
    (24, "hints: rubbish in the unused bytes, every place"),
    (25, "hints: counts that fall"),
    (30, "c~: one bit changed, every bit"),
    (31, "z, hint, key, message: one bit changed"),
    (40, "keys: t1 = 0"),
    (41, "keys: t1 = 1023 everywhere"),
    (42, "keys: t1 of 0 and 1023 mixed, few 1 and 1022"),
    (43, "keys: random bytes"),
    (44, "keys: a matrix candidate of q-1"),
    (45, "keys: a matrix candidate of q or q+1"),
    (46, "keys: rho all 0 or all 255"),
    (50, "contexts of 0..255 bytes"),
    (51, "contexts of 256 bytes and more"),
    (52, "context and message shifted, other prefixes"),
    (55, "messages of 0..600, 1344 and up to 100000 bytes"),
    (56, "lengths of key and signature wrong"),
    (60, "rounding: r aimed at each border, no hint, all 44 steps"),
    (61, "rounding: r aimed at each border, hint, all 44 steps"),
    (62, "rounding: as 60 and 61, c~ for the neighbouring step"),
    (63, "rounding: A z = 0"),
    (70, "random: ordinary signer"),
    (71, "random: signer without rejection rules"),
    (72, "random: any z and hint, key with t1 = 0"),
    (73, "random: r aimed at a border"),
    (74, "random: one byte changed"),
    (75, "random: hints badly written"),
    (76, "random: small t1"),
    (77, "random: wrong z or hint next to a border"),
];
/// Where the rounding changes: r = 2γ2·r1 + r0 for a step r1 and one of these offsets r0.
pub const OFF: [i64; 10] = [-GAMMA2 + 1, -GAMMA2 + 2, -2, -1, 0, 1, 2, GAMMA2 - 1, GAMMA2, GAMMA2 + 1];

/// The cases made so far, and a function that sees each one (for the counts).
pub struct Out<'a> {
    pub v: Vec<Case>,
    pub f: Option<&'a mut dyn FnMut(&Case, &Option<Seen>)>,
}
impl Out<'_> {
    /// Adds a case. `exp` is the answer that follows from how the case was made; the reference has
    /// to agree, or the program stops. None: the reference decides.
    pub fn push(&mut self, fam: u16, exp: Option<bool>, p: &PublicKey, ctx: &[u8], msg: &[u8], sig: Vec<u8>) {
        let (ans, seen) = verify(p, ctx, msg, &sig);
        if let Some(e) = exp {
            if e != ans {
                panic!("family {fam}: made for {e}, reference says {ans}, case {}", self.v.len())
            }
        }
        let c = Case { fam, exp: ans as u8, pk: p.bytes.clone(), ctx: ctx.to_vec(), msg: msg.to_vec(), sig };
        if let Some(f) = self.f.as_mut() {
            f(&c, &seen)
        }
        self.v.push(c);
    }
}
/// The public key with t1 = 0.
pub fn key0(rho: &[u8]) -> PublicKey {
    PublicKey::new(&PublicKey::encode(rho, &ZERO_VEC))
}
/// The matrix in normal form.
pub fn normal_a(p: &PublicKey) -> [Vec4; 4] {
    p.a.map(|r| r.map(|a| intt(&a)))
}
/// Hint bytes written by hand: `list` in the first 80 bytes, then the four counts.
fn raw(list: &[(usize, &[u8])], ends: [u8; 4]) -> [u8; 84] {
    let mut y = [0; 84];
    for (at, b) in list {
        y[*at..*at + b.len()].copy_from_slice(b)
    }
    y[80..].copy_from_slice(&ends);
    y
}
/// The hint with these indices in its four rows.
fn set(rows: [&[u8]; 4]) -> Hint {
    let mut hh = NO_HINT;
    for i in 0..4 {
        for &j in rows[i] {
            hh[i][j as usize] = 1
        }
    }
    hh
}

pub fn border(o: &mut Out, seed: u64) {
    let mut r = Rng(seed);
    let k0: Vec<PublicKey> = (0..4).map(|_| key0(&r.bytes(32))).collect();
    let an = normal_a(&k0[0]);
    let ks: Vec<Key> = (0..4).map(|_| Key::new(&r.bytes(32))).collect();
    let ctx: Vec<u8> = r.bytes(32);
    let msg = r.bytes(40);
    let pre = [0u8, 32];
    let m: [&[u8]; 3] = [&pre, &ctx, &msg];
    let hb0 = |hh: &Hint| hint_pack(hh).unwrap();
    // 10-12, 15: the norm of z, at every one of the 1,024 places
    for pos in 0..1024 {
        let p = &k0[pos % 4];
        let base = rand_z(&mut r).map(|q| q.map(|c| c / 2));
        let hh = rand_hint(&mut r, 40);
        for (fam, e, vals) in [
            (10, true, &[BOUND - 1, 1 - BOUND][..]),
            (11, false, &[BOUND, -BOUND]),
            (12, false, &[GAMMA1, 1 - GAMMA1, BOUND + 1, -BOUND - 1]),
        ] {
            for &v in vals {
                let mut z = base;
                z[pos / 256][pos % 256] = v;
                o.push(fam, Some(e), p, &ctx, &msg, forge0(p, &m, &z, &hh, &hb0(&hh)))
            }
        }
    }
    let mut v = 1 - BOUND;
    while v < BOUND {
        let z: Vec4 = core::array::from_fn(|_| {
            core::array::from_fn(|_| {
                let x = v.min(BOUND - 1);
                v += 1;
                x
            })
        });
        o.push(15, Some(true), &k0[1], &ctx, &msg, forge0(&k0[1], &m, &z, &NO_HINT, &hb0(&NO_HINT)))
    }
    // 13, 14: the same norms from an ordinary key, with a signer that leaves out only that rule
    for i in 0..60 {
        let k = &ks[i % 4];
        for (fam, e, v) in [(13, true, BOUND - 1), (14, false, BOUND)] {
            let s = sign(k, &m, &mut r, ZRule::Exactly(v), true).unwrap();
            o.push(fam, Some(e), &k.p, &ctx, &msg, s)
        }
    }
    // 20-25: hints. A key with t1 = 0 takes any hint.
    let p = &k0[2];
    let all: Vec<u8> = (0..=255).collect();
    let e: &[u8] = &[];
    let good = |o: &mut Out, r: &mut Rng, hh: &Hint| {
        let z = rand_z(r);
        o.push(20, Some(true), p, &ctx, &msg, forge0(p, &m, &z, hh, &hb0(hh)))
    };
    for row in 0..4 {
        for list in [&all[..80], &all[176..], &all[0..1], &all[255..], &[0, 255], &all[60..139]] {
            let mut rows = [e; 4];
            rows[row] = list;
            good(o, &mut r, &set(rows))
        }
    }
    for rows in [
        [e; 4],
        [&[200, 201], &[5], &[4], &[3]],
        [&[7], &[7], &[7], &[7]],
        [&[0], &[0], &[0], &[0]],
        [&[255], &[0], &[255], &[0]],
        [&all[..20], &all[..20], &all[..20], &all[..20]],
        [e, e, e, &all[100..180]],
        [&all[..79], e, e, &[1]],
    ] {
        good(o, &mut r, &set(rows))
    }
    for n in 0..=80 {
        for _ in 0..4 {
            let hh = rand_hint(&mut r, n);
            good(o, &mut r, &hh)
        }
    }
    for t in 0..600 {
        // a good hint, then two neighbours in one row exchanged, or one made equal to its neighbour
        let n = 2 + r.us(79);
        let hh = rand_hint(&mut r, n);
        let y = hb0(&hh);
        let z = rand_z(&mut r);
        let starts = [0, y[80], y[81], y[82]];
        let row = r.us(4);
        let (a, b) = (starts[row] as usize, y[80 + row] as usize);
        if b < a + 2 {
            continue;
        }
        let i = a + r.us(b - a - 1);
        let mut s = y;
        s.swap(i, i + 1);
        o.push(21, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &hh, &s));
        let mut s = y;
        if t % 4 == 0 {
            s[a..b].reverse()
        } else {
            let j = a + r.us(b - a);
            if j == i {
                continue;
            }
            s.swap(i, j)
        }
        o.push(21, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &hh, &s));
        let mut s = y;
        s[i + 1] = s[i];
        let mut len = hh;
        len[row][y[i + 1] as usize] = 0;
        o.push(22, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &len, &s));
    }
    for ix in [0u8, 1, 128, 255] {
        for row in 0..4 {
            let z = rand_z(&mut r);
            let mut ends = [0; 4];
            for q in row..4 {
                ends[q] = 2
            }
            let mut rows = [e; 4];
            let one = [ix];
            rows[row] = &one;
            o.push(
                22,
                Some(false),
                p,
                &ctx,
                &msg,
                forge0(p, &m, &z, &set(rows), &raw(&[(0, &[ix, ix])], ends)),
            );
            ends = [0; 4];
            for q in row..4 {
                ends[q] = 80
            }
            let y = raw(&[(0, &[ix; 80])], ends);
            o.push(22, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &set(rows), &y))
        }
    }
    // 23: the last count 81..255, and an inner count above 80; read with and without a limit of 80
    for c in 81..=255u8 {
        for row in 0..4 {
            let z = rand_z(&mut r);
            let mut ends = [0; 4];
            for q in row..4 {
                ends[q] = c
            }
            let y = raw(&[(0, &all[..80])], ends);
            let mut rows = [e; 4];
            rows[row] = &all[..80];
            o.push(23, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &set(rows), &y));
            let mut hh = set(rows);
            if c <= 84 {
                for &j in &y[80..c as usize] {
                    hh[row][j as usize] = 1
                }
                o.push(23, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &hh, &y))
            }
            if row < 3 {
                let mut ends = [0; 4];
                for q in 0..4 {
                    ends[q] = if q < row {
                        0
                    } else if q == row {
                        c
                    } else {
                        80
                    }
                }
                o.push(
                    23,
                    Some(false),
                    p,
                    &ctx,
                    &msg,
                    forge0(p, &m, &z, &set(rows), &raw(&[(0, &all[..80])], ends)),
                )
            }
        }
    }
    // 24: one byte that is not 0 behind the last hint
    for at in 0..80 {
        for (q, val) in [1u8, 255, 0].into_iter().enumerate() {
            let val = if q == 2 { 2 + r.us(253) as u8 } else { val };
            for n in [at, r.us(at + 1), 0] {
                let hh = rand_hint(&mut r, n);
                let mut y = hb0(&hh);
                y[at] = val;
                let z = rand_z(&mut r);
                o.push(24, Some(false), p, &ctx, &msg, forge0(p, &m, &z, &hh, &y))
            }
        }
    }
    // 25: counts that fall, with c̃ for three ways to read them: the row is empty, the row starts at
    // the smaller count, or as before the change
    for _ in 0..400 {
        let n = 2 + r.us(79);
        let hh = rand_hint(&mut r, n);
        let mut y = hb0(&hh);
        let row = 1 + r.us(3);
        if y[79 + row] == 0 {
            continue;
        }
        y[80 + row] = r.below(y[79 + row] as u64) as u8;
        if row < 3 && r.us(2) == 0 {
            for q in row + 1..4 {
                y[80 + q] = y[80 + row]
            }
        }
        let z = rand_z(&mut r);
        let mut l = [NO_HINT; 3];
        for (way, l) in l.iter_mut().enumerate() {
            let mut ix = 0usize;
            for i in 0..4 {
                let end = y[80 + i] as usize;
                while ix < end {
                    l[i][y[ix] as usize] = 1;
                    ix += 1
                }
                if way == 1 {
                    ix = end
                }
            }
            if way == 2 {
                *l = hh
            }
        }
        for l in &l {
            o.push(25, Some(false), p, &ctx, &msg, forge0(p, &m, &z, l, &y))
        }
    }
    // 30, 31: one bit changed in a good signature, its key, its message or its context
    let k = &ks[0];
    let s = sign(k, &m, &mut r, ZRule::Rule, true).unwrap();
    o.push(70, Some(true), &k.p, &ctx, &msg, s.clone());
    for bit in 0..256 {
        let mut s = s.clone();
        s[bit / 8] ^= 1 << (bit % 8);
        o.push(30, Some(false), &k.p, &ctx, &msg, s)
    }
    for _ in 0..600 {
        let bit = 256 + r.us(8 * (SIG - 32));
        let mut t = s.clone();
        t[bit / 8] ^= 1 << (bit % 8);
        o.push(31, None, &k.p, &ctx, &msg, t)
    }
    for _ in 0..300 {
        let bit = r.us(8 * PK);
        let mut b = k.p.bytes.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        o.push(31, Some(false), &PublicKey::new(&b), &ctx, &msg, s.clone())
    }
    for bit in 0..320 {
        let mut b = msg.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        o.push(31, Some(false), &k.p, &ctx, &b, s.clone())
    }
    for bit in 0..256 {
        let mut b = ctx.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        o.push(31, Some(false), &k.p, &b, &msg, s.clone())
    }
    // 40-46: keys. Any 1,312 bytes are a key. 44 and 45 look for keys whose matrix is sampled from a
    // candidate next to q.
    for i in 0..200 {
        let q = key0(&r.bytes(32));
        let z = if i % 5 == 0 { ZERO_VEC } else { rand_z(&mut r) };
        let hh = rand_hint(&mut r, i % 81);
        o.push(40, Some(true), &q, &ctx, &msg, forge0(&q, &m, &z, &hh, &hb0(&hh)));
        let mut s = forge0(&q, &m, &z, &hh, &hb0(&hh));
        s[i % 32] ^= 4;
        o.push(40, Some(false), &q, &ctx, &msg, s)
    }
    for i in 0..400 {
        let rho = r.bytes(32);
        let mut t1 = [[1023; 256]; 4];
        let fam = if i < 150 { 41 } else { 42 };
        if fam == 42 {
            for c in t1.iter_mut().flatten() {
                if r.us(2) == 0 {
                    *c = 0
                }
            }
            for _ in 0..r.us(3) {
                t1[r.us(4)][r.us(256)] = [1, 1022][r.us(2)]
            }
        }
        let q = PublicKey::new(&PublicKey::encode(&rho, &t1));
        let s = loop {
            if let Some(s) = forge_small(&q, &m, &rand_z(&mut r)) {
                break s;
            }
        };
        o.push(fam, Some(true), &q, &ctx, &msg, s.clone());
        let mut b = s;
        b[i % 32] ^= 1;
        o.push(fam, Some(false), &q, &ctx, &msg, b)
    }
    for _ in 0..300 {
        let mut b = r.bytes(PK);
        if r.us(4) == 0 {
            b.fill(255)
        }
        let q = PublicKey::new(&b);
        o.push(43, None, &q, &ctx, &msg, s.clone());
        let mut b = vec![0; 32];
        encode_z(&rand_z(&mut r), &mut b);
        b[..32].copy_from_slice(&r.bytes(32));
        let hh = rand_hint(&mut r, 50);
        b.extend(hb0(&hh));
        o.push(43, Some(false), &q, &ctx, &msg, b)
    }
    let (mut n44, mut n45) = (0, 0);
    while n44 < 12 || n45 < 24 {
        let rho = r.bytes(32);
        let (mut a, mut b) = (0, 0);
        for i in 0..16u8 {
            rej_ntt_poly(&rho, i & 3, i >> 2, |c| {
                if c == Q - 1 {
                    a += 1
                }
                if c == Q || c == Q + 1 {
                    b += 1
                }
            });
        }
        for (n, hit, fam) in [(&mut n44, a, 44), (&mut n45, b, 45)] {
            if hit > 0 {
                *n += 1;
                let q = key0(&rho);
                let z = rand_z(&mut r);
                let hh = rand_hint(&mut r, 30);
                o.push(fam, Some(true), &q, &ctx, &msg, forge0(&q, &m, &z, &hh, &hb0(&hh)));
            }
        }
    }
    for b in [0u8, 255] {
        for _ in 0..10 {
            let q = key0(&[b; 32]);
            let z = rand_z(&mut r);
            let hh = rand_hint(&mut r, 80);
            o.push(46, Some(true), &q, &ctx, &msg, forge0(&q, &m, &z, &hh, &hb0(&hh)))
        }
    }
    // 50-52: contexts. For 51, signatures over six ways to write a length that does not fit a byte.
    for n in 0..=255usize {
        let c = r.bytes(n);
        let k = &ks[n % 4];
        let s = sign(k, &[&[0, n as u8], &c, &msg], &mut r, ZRule::Rule, true).unwrap();
        o.push(50, Some(true), &k.p, &c, &msg, s)
    }
    for n in [256usize, 257, 258, 300, 511, 512, 513, 768, 1024, 65535, 65536, 65537, 65568] {
        let c = r.bytes(n);
        let k = &ks[n % 4];
        let ln = n as u32;
        for (pre, cc) in [
            (vec![0, n as u8], &c[..]),
            (vec![0, 255], &c[..255]),
            (vec![0, 255], &c[..]),
            (vec![0, n as u8], &c[..n % 256]),
            ([&[0][..], &ln.to_le_bytes()].concat(), &c[..]),
            (vec![0, 0], &[][..]),
        ] {
            let s = sign(k, &[&pre, cc, &msg], &mut r, ZRule::Rule, true).unwrap();
            o.push(51, Some(false), &k.p, &c, &msg, s)
        }
    }
    for i in 0..40usize {
        let k = &ks[i % 4];
        let n = 1 + r.us(31);
        let whole = [&ctx[..], &msg].concat();
        let s = sign(k, &m, &mut r, ZRule::Rule, true).unwrap();
        o.push(52, Some(false), &k.p, &whole[..32 - n], &whole[32 - n..], s.clone());
        o.push(52, Some(false), &k.p, &whole[..32 + n], &whole[32 + n..], s.clone());
        o.push(52, Some(false), &k.p, &[], &msg, s);
        for pre in [&[1u8, 32][..], &[0], &[32], &[], &[32, 0], &[0, 0], &[0, 33]] {
            let s = sign(k, &[pre, &ctx, &msg], &mut r, ZRule::Rule, true).unwrap();
            o.push(52, Some(false), &k.p, &ctx, &msg, s)
        }
    }
    // 55, 56: lengths of messages, then of keys and signatures
    for n in (0..=600usize).chain([1344, 1232, 4096, 8192, 12288, 65535, 65536, 100000]) {
        let mm = r.bytes(n);
        let k = &ks[n % 4];
        for c in [&ctx[..], &[]] {
            let s = sign(k, &[&[0, c.len() as u8], c, &mm], &mut r, ZRule::Rule, true).unwrap();
            o.push(55, Some(true), &k.p, c, &mm, s.clone());
            if n > 0 && n % 8 == 0 {
                let mut b = mm.clone();
                b[n - 1] ^= 128;
                o.push(55, Some(false), &k.p, c, &b, s)
            }
        }
    }
    for n in [0usize, 1, 32, 2336, 2416, 2419, 2421, 2424, 3309, 4627] {
        let mut t = s.clone();
        t.resize(n, 0);
        o.push(56, Some(false), &ks[0].p, &ctx, &msg, t)
    }
    for n in [0usize, 32, 1311, 1313, 1952, 2592] {
        let mut b = ks[0].p.bytes.clone();
        b.resize(n, 0);
        o.v.push(Case { fam: 56, exp: 0, pk: b, ctx: ctx.clone(), msg: msg.clone(), sig: s.clone() })
    }
    // 60-63: rounding. One coefficient of w′approx is put on each border of each step.
    let p = &k0[0];
    for step in 0..=44i64 {
        for off in OFF {
            let t = step * 2 * GAMMA2 + off;
            if t < 0 || t >= Q {
                continue;
            }
            for _ in 0..3 {
                aimed(o, p, &an, &mut r, t, &ctx, &msg, [60, 61, 62])
            }
        }
    }
    for t in [
        Q - 1,
        Q - 2,
        Q - 3,
        Q - GAMMA2 - 2,
        Q - GAMMA2 - 1,
        Q - GAMMA2,
        Q - GAMMA2 + 1,
        Q - GAMMA2 + 2,
        Q / 2,
        Q / 2 + 1,
        1 << 22,
        1 << 21,
        127,
        128,
        129,
        (1 << 23) - 8192,
    ] {
        for _ in 0..12 {
            aimed(o, p, &an, &mut r, mod_q(t), &ctx, &msg, [60, 61, 62])
        }
    }
    for n in 0..=80 {
        let hh = rand_hint(&mut r, n);
        o.push(63, Some(true), p, &ctx, &msg, forge0(p, &m, &ZERO_VEC, &hh, &hb0(&hh)))
    }
}
/// Four cases with one coefficient of w′approx equal to `t`: without a hint there (families fam[0]),
/// with one (fam[1]), and after each the same with c̃ for the neighbouring step (fam[2]).
pub fn aimed(
    o: &mut Out,
    p: &PublicKey,
    an: &[Vec4; 4],
    r: &mut Rng,
    t: i64,
    ctx: &[u8],
    msg: &[u8],
    fam: [u16; 3],
) {
    let (i, n) = (r.us(4), r.us(256));
    let mut z = rand_z(r);
    let w = p.az(&z);
    if !aim(an, &w, &mut z, i, n, t, r) {
        return;
    }
    let w = p.az(&z);
    assert_eq!(w[i][n], t);
    let mu = mu(&p.tr, &[&[0, ctx.len() as u8], ctx, msg]);
    let cnt = r.us(80);
    let mut hh = rand_hint(r, cnt);
    for hv in [0u8, 1] {
        hh[i][n] = hv;
        let mut w1 = w1_of(&w, &hh);
        let y = hint_pack(&hh).unwrap();
        o.push(fam[hv as usize], Some(true), p, ctx, msg, sig_of(&finish(&mu, &w1), &z, &y));
        let good = w1[i][n];
        let d = if r.us(2) == 0 { 1 } else { STEPS - 1 };
        w1[i][n] = (good + d) % STEPS;
        o.push(fam[2], Some(false), p, ctx, msg, sig_of(&finish(&mu, &w1), &z, &y));
    }
}
