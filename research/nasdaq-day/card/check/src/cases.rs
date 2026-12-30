// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Signatures at the edges of the rule: every case has a name, and the card, sig8 and `verify_strict` of ed25519-dalek have to say the same about it.

use {
    curve25519_dalek::{EdwardsPoint, Scalar, constants::{ED25519_BASEPOINT_POINT as B, EIGHT_TORSION}, edwards::CompressedEdwardsY},
    ed25519_dalek::{Signer, SigningKey},
    num_bigint::BigUint,
    rand::{Rng, RngCore, rngs::StdRng},
    sha2::{Digest, Sha512},
};

pub struct Case {
    pub name: &'static str,
    pub sig: [u8; 64],
    pub key: [u8; 32],
    pub message: Vec<u8>,
    /// what the rule says, where the case was built so that it is known
    pub want: Option<bool>,
}

fn bytes32(x: &BigUint) -> [u8; 32] {
    let mut b = x.to_bytes_le();
    assert!(b.len() <= 32);
    b.resize(32, 0);
    b.try_into().unwrap()
}
fn join(r: [u8; 32], s: [u8; 32]) -> [u8; 64] {
    let mut sig = [0; 64];
    sig[..32].copy_from_slice(&r);
    sig[32..].copy_from_slice(&s);
    sig
}
fn k(r: &[u8; 32], a: &[u8; 32], m: &[u8]) -> Scalar {
    Scalar::from_bytes_mod_order_wide(&Sha512::new().chain_update(r).chain_update(a).chain_update(m).finalize().into())
}
fn scalar(random: &mut StdRng) -> Scalar {
    let mut b = [0; 64];
    random.fill_bytes(&mut b);
    Scalar::from_bytes_mod_order_wide(&b)
}
fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// Every encoding whose y is that of a point of small order: y below p and, where there is room, y + p, each with both sign bits.
pub fn small() -> Vec<[u8; 32]> {
    let p = (BigUint::from(1u32) << 255u32) - 19u32;
    let mut list = vec![];
    for y in crate::small::y() {
        for y in [y.clone(), y + &p] {
            if y.bits() <= 255 {
                let b = bytes32(&y);
                let mut c = b;
                c[31] |= 128;
                list.extend([b, c]);
            }
        }
    }
    list
}

/// Four of the five vectors of RFC 8032, 7.1 (all but the one with 1,023 bytes; `all` has messages of every length)
pub fn rfc() -> Vec<Case> {
    let sha = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
    [
        ("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "", "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"),
        ("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c", "72", "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"),
        ("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025", "af82", "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a"),
        ("ec172b93ad5e563bf4932c70e1245034c35467ef2efd4d64ebf819683467e2bf", sha, "dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b58909351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704"),
    ]
    .into_iter()
    .map(|(key, message, sig)| Case { name: "RFC 8032", sig: hex(sig).try_into().unwrap(), key: hex(key).try_into().unwrap(), message: hex(message), want: Some(true) })
    .collect()
}

pub fn all(random: &mut StdRng) -> Vec<Case> {
    let mut list = rfc();
    let p = (BigUint::from(1u32) << 255u32) - 19u32;
    let l = (BigUint::from(1u32) << 252u32) + BigUint::parse_bytes(b"27742317777372353535851937790883648493", 10).unwrap();
    let small = small();
    let text = |random: &mut StdRng, n: usize| {
        let mut m = vec![0; n];
        random.fill_bytes(&mut m);
        m
    };
    let person = |random: &mut StdRng| {
        let mut b = [0; 32];
        random.fill_bytes(&mut b);
        SigningKey::from_bytes(&b)
    };

    // every length of the message
    for n in (0..=1400).chain((1400..4200).step_by(13)) {
        for turn in 0..3 {
            let (who, m) = (person(random), text(random, n));
            let mut sig = who.sign(&m).to_bytes();
            let mut message = m.clone();
            // the same with one byte more, one less, or a changed last byte
            let want = match turn {
                0 => true,
                1 => {
                    if random.r#gen() || n == 0 { message.push(0) } else { message.pop().unwrap(); }
                    false
                }
                _ => {
                    match message.last_mut() { Some(last) => *last ^= 1 << random.gen_range(0..8), None => sig[0] ^= 1 }
                    false
                }
            };
            list.push(Case { name: "length of the message", sig, key: who.verifying_key().to_bytes(), message, want: Some(want) });
        }
    }

    // S at its borders. S + L solves the same equation and must not be taken.
    for _ in 0..200 {
        let (who, m) = (person(random), text(random, 250));
        let good = who.sign(&m).to_bytes();
        let key = who.verifying_key().to_bytes();
        let (r, s): ([u8; 32], [u8; 32]) = (good[..32].try_into().unwrap(), good[32..].try_into().unwrap());
        let real = BigUint::from_bytes_le(&s);
        let mut more = vec![BigUint::from(0u32), BigUint::from(1u32), &l - 1u32, l.clone(), &l + 1u32, (BigUint::from(1u32) << 253u32) - 1u32, (BigUint::from(1u32) << 256u32) - 1u32, BigUint::from(1u32) << 255u32, BigUint::from(1u32) << 252u32];
        for i in 1..16u32 {
            more.push(&real + &l * i);
        }
        for bit in 252..256u32 {
            more.push(&real | BigUint::from(1u32) << bit);
        }
        for s in more {
            if s.bits() <= 256 && s != real {
                list.push(Case { name: "S at a border", sig: join(r, bytes32(&s)), key, message: m.clone(), want: Some(false) });
            }
        }
        list.push(Case { name: "S at a border", sig: good, key, message: m.clone(), want: Some(true) });
    }

    // keys and R of small order, in every encoding, with S that solves the equation where it can be solved
    let one = Scalar::ONE;
    for a in &small {
        for r in &small {
            for n in 0..40u8 {
                let m = [n, 1, 2, 3].to_vec();
                for s in [Scalar::ZERO, one, scalar(random)] {
                    list.push(Case { name: "A and R of small order", sig: join(*r, s.to_bytes()), key: *a, message: m.clone(), want: Some(false) });
                }
            }
        }
    }
    for a in &small {
        // A small, R = [S]B - [k]A normal: the plain check of dalek takes these, the strict one does not
        for n in 0..200u32 {
            let s = scalar(random);
            let m = n.to_le_bytes().to_vec();
            let Some(point) = CompressedEdwardsY(*a).decompress() else {
                list.push(Case { name: "A of small order", sig: join((s * B).compress().0, s.to_bytes()), key: *a, message: m, want: Some(false) });
                continue;
            };
            for t in EIGHT_TORSION {
                let r = (s * B - t).compress().0;
                if k(&r, a, &m) * point == t {
                    list.push(Case { name: "A of small order, the equation holds", sig: join(r, s.to_bytes()), key: *a, message: m.clone(), want: Some(false) });
                }
            }
        }
    }
    for r in &small {
        // R small, A normal: S = k a solves the equation up to the small part
        for n in 0..100u32 {
            let a = scalar(random);
            let key = (a * B).compress().0;
            let m = n.to_le_bytes().to_vec();
            list.push(Case { name: "R of small order", sig: join(*r, (k(r, &key, &m) * a).to_bytes()), key, message: m, want: Some(false) });
        }
    }

    // keys with a part of small order: A = aB + T, R = rB + U, S = r + k a. The equation holds without the factor 8 only if U = -[k]T.
    for (i, t) in EIGHT_TORSION.iter().enumerate() {
        for u in EIGHT_TORSION {
            for n in 0..60u32 {
                let (a, r) = (scalar(random), scalar(random));
                let key: EdwardsPoint = a * B + t;
                let key = key.compress().0;
                let rr = (r * B + u).compress().0;
                let m = text(random, 200 + n as usize);
                let kk = k(&rr, &key, &m);
                let want = u == -(kk * t);
                list.push(Case { name: if i == 0 { "R with a small part" } else { "A with a small part" }, sig: join(rr, (r + kk * a).to_bytes()), key, message: m, want: Some(want) });
            }
        }
    }

    // y of p and more: only 0 to 18 have a second encoding. Keys that are on the curve or not, with R of the same kind.
    let mut odd = vec![];
    for y in 0..19u32 {
        for y in [BigUint::from(y), &p + y] {
            let b = bytes32(&y);
            let mut c = b;
            c[31] |= 128;
            odd.extend([b, c]);
        }
    }
    for x in &odd {
        for _ in 0..40 {
            let (who, m) = (person(random), text(random, 100));
            let good = who.sign(&m).to_bytes();
            let (r, s): ([u8; 32], [u8; 32]) = (good[..32].try_into().unwrap(), good[32..].try_into().unwrap());
            list.push(Case { name: "A with y at a border", sig: good, key: *x, message: m.clone(), want: Some(false) });
            list.push(Case { name: "R with y at a border", sig: join(*x, s), key: who.verifying_key().to_bytes(), message: m.clone(), want: Some(false) });
            let other = odd[random.gen_range(0..odd.len())];
            list.push(Case { name: "A and R with y at a border", sig: join(other, s), key: *x, message: m, want: Some(false) });
            let _ = r;
        }
    }

    // any 32 bytes as a key: half of them are not on the curve. And the sign bits.
    for _ in 0..20_000 {
        let (who, m) = (person(random), text(random, 60));
        let good = who.sign(&m).to_bytes();
        let mut key = [0; 32];
        random.fill_bytes(&mut key);
        list.push(Case { name: "any bytes as a key", sig: good, key, message: m.clone(), want: Some(false) });
        let mut key = who.verifying_key().to_bytes();
        key[31] ^= 128;
        list.push(Case { name: "sign of A", sig: good, key, message: m.clone(), want: Some(false) });
        let mut sig = good;
        sig[31] ^= 128;
        list.push(Case { name: "sign of R", sig, key: who.verifying_key().to_bytes(), message: m.clone(), want: Some(false) });
        list.push(Case { name: "good", sig: good, key: who.verifying_key().to_bytes(), message: m, want: Some(true) });
    }
    list
}
