// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The table of the base point, and [s]B - [k]A for numbers k and s that no hash would give: with digits at their borders, for keys of every order.

use {
    curve25519_dalek::{EdwardsPoint, Scalar, constants::{ED25519_BASEPOINT_POINT as B, EIGHT_TORSION}},
    num_bigint::BigUint,
    rand::{Rng, RngCore, rngs::StdRng},
    sigcard::Card,
};

fn words(b: &[u8; 32]) -> Vec<u32> {
    b.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}

pub fn run(card: &Card, program: usize, random: &mut StdRng) -> usize {
    let p = (BigUint::from(1u32) << 255u32) - 19u32;
    let d = BigUint::parse_bytes(b"37095705934669439343138083508754565189542113879843219016388785533085940283555", 10).unwrap();
    let half = (&p + 1u32) / 2u32;
    let count = (1 << 14) + 1;
    let mut base = vec![0u32; count * 24];
    card.experiment(program, "base_table", &[], &mut base, count, &[count as u32]).unwrap();
    let (mut wrong, mut point) = (0, EdwardsPoint::default());
    for e in base.chunks(24) {
        let [sum, difference, dt] = [0, 8, 16].map(|i| BigUint::from_slice(&e[i..i + 8]));
        let y = (&sum + &difference) * &half % &p;
        let x = (&sum + &p - &difference) * &half % &p;
        let mut b = y.to_bytes_le();
        b.resize(32, 0);
        b[31] |= (x.bit(0) as u8) << 7;
        wrong += (b != point.compress().0 || sum >= p || difference >= p || dt != &x * &y * 2u32 * &d % &p) as usize;
        point += B;
    }
    println!("table of the base point: {count} entries, {wrong} wrong");

    // numbers below L whose digits are at a border: 5 bits for k, 15 for s
    let l = (BigUint::from(1u32) << 252u32) + BigUint::parse_bytes(b"27742317777372353535851937790883648493", 10).unwrap();
    let pick = |random: &mut StdRng, bits: u32| -> Scalar {
        let x = match random.gen_range(0..6) {
            0 => BigUint::from(random.gen_range(0..40u32)),
            1 => &l - random.gen_range(1..40u32),
            2 => (BigUint::from(1u32) << random.gen_range(0..253u32)) + random.gen_range(0..2u32),
            3 | 4 => {
                // every digit is 0, 1, half, half - 1, half + 1 or all ones
                let (mut x, h) = (BigUint::from(0u32), 1u32 << (bits - 1));
                for _ in 0..253u32.div_ceil(bits) {
                    x = (x << bits) + [0, 1, h, h - 1, h + 1, 2 * h - 1][random.gen_range(0..6)];
                }
                x
            }
            _ => {
                let mut b = [0; 40];
                random.fill_bytes(&mut b);
                BigUint::from_bytes_le(&b)
            }
        } % &l;
        let mut b = x.to_bytes_le();
        b.resize(32, 0);
        Scalar::from_canonical_bytes(b.try_into().unwrap()).unwrap()
    };
    let n = 300_000;
    let (mut input, mut want) = (Vec::with_capacity(n * 24), Vec::with_capacity(n * 8));
    let keys: Vec<EdwardsPoint> = (0..1000)
        .map(|i| {
            let t = EIGHT_TORSION[random.gen_range(0..8)];
            match i {
                0..8 => EIGHT_TORSION[i], // of small order: `check` refuses them, the formulas hold all the same
                8..16 => B + EIGHT_TORSION[i - 8],
                16..24 => -B + EIGHT_TORSION[i - 16],
                _ if i % 2 == 0 => pick(random, 5) * B,
                _ => pick(random, 5) * B + t,
            }
        })
        .collect();
    let packed: Vec<Vec<u32>> = keys.iter().map(|k| words(&k.compress().0)).collect();
    for i in 0..n {
        let a = if i % 3 == 0 { random.gen_range(0..24) } else { random.gen_range(0..keys.len()) };
        let (k, s) = (pick(random, 5), pick(random, 15));
        // now and then both parts are the same point or cancel out
        let s = if a >= 8 && a < 24 && i % 7 == 0 { if a < 16 { k } else { -k } } else { s };
        input.extend(&packed[a]);
        input.extend(words(&k.to_bytes()));
        input.extend(words(&s.to_bytes()));
        want.extend(words(&(s * B - k * keys[a]).compress().0));
    }
    let mut output = vec![0u32; n * 8];
    let tables = vec![0u32; n * 17 * 32];
    card.experiment(program, "probe_walk", &[&input, &base, &tables], &mut output, n, &[n as u32]).unwrap();
    let bad = output.chunks(8).zip(want.chunks(8)).filter(|(a, b)| a != b).count();
    println!("[s]B - [k]A: {n} cases, {bad} wrong");
    wrong + bad
}
