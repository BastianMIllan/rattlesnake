// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The parts of the program for the card, each alone, against big numbers and libraries of the processor.

use {
    curve25519_dalek::edwards::CompressedEdwardsY,
    num_bigint::BigUint,
    rand::{Rng, RngCore, rngs::StdRng},
    sha2::{Digest, Sha512},
    sigcard::Card,
};

fn number(words: &[u32]) -> BigUint {
    BigUint::from_slice(words)
}
fn words(x: &BigUint, n: usize) -> Vec<u32> {
    let mut w = x.to_u32_digits();
    assert!(w.len() <= n);
    w.resize(n, 0);
    w
}

pub fn run(card: &Card, program: usize, random: &mut StdRng) -> usize {
    let one = BigUint::from(1u32);
    let p = (&one << 255u32) - 19u32;
    let l = (&one << 252u32) + BigUint::parse_bytes(b"27742317777372353535851937790883648493", 10).unwrap();
    let all = (&one << 256u32) - 1u32;
    // the numbers where a carry can go wrong, and their neighbours
    let mut edges: Vec<BigUint> = vec![];
    for middle in [BigUint::from(0u32), p.clone(), &p * 2u32, l.clone(), &l * 2u32, &l * 8u32, &one << 255u32, &one << 256u32, &one << 252u32, &one << 224u32, &one << 32u32, &one << 128u32, (&one << 256u32) - 38u32, (&one << 255u32) + 38u32, (&one << 256u32) - 1444u32] {
        for d in 0..42u32 {
            edges.push(&middle + d);
            if middle >= BigUint::from(d) {
                edges.push(&middle - d);
            }
        }
    }
    edges.retain(|x| *x <= all);
    edges.sort();
    edges.dedup();
    let some = |random: &mut StdRng| -> Vec<u32> {
        match random.gen_range(0..4) {
            0 => words(&edges[random.gen_range(0..edges.len())], 8),
            // words of only ones and only zeros
            1 => (0..8).map(|_| [0, !0, 1, 0x8000_0000, 0x7fff_ffff, random.next_u32()][random.gen_range(0..6)]).collect(),
            _ => (0..8).map(|_| random.next_u32()).collect(),
        }
    };
    let mut bad = 0;
    let names = ["mul", "sq", "add", "sub", "canon", "invert", "root", "reduce", "equal", "small", "decompress", "less"];
    for (what, name) in names.iter().enumerate() {
        // every pair of edges first, then mixed ones
        let pairs = edges.len() * edges.len();
        let n = if matches!(what, 5 | 6 | 10) { 200_000 } else { pairs + 1_000_000 };
        let mut input = Vec::with_capacity(n * 16);
        for i in 0..n {
            if i < pairs && n > pairs {
                input.extend(words(&edges[i / edges.len()], 8));
                input.extend(words(&edges[i % edges.len()], 8));
            } else {
                input.extend(some(random));
                let twin = what == 8 && random.r#gen();
                let mut b = if twin { input[input.len() - 8..].to_vec() } else { some(random) };
                if twin {
                    // the same number modulo p in another form
                    let x = number(&b) % &p;
                    let f = [x.clone(), &x + &p][random.gen_range(0..2)].clone();
                    b = words(&f, 8);
                }
                input.extend(b);
            }
        }
        if what == 9 {
            // the encodings of small order that are below p, and their neighbours
            for (i, y) in crate::small::y().into_iter().enumerate() {
                input[16 * i..16 * i + 8].copy_from_slice(&words(&y, 8));
            }
        }
        let mut output = vec![0u32; n * 8];
        card.experiment(program, "probe", &[&input], &mut output, n, &[n as u32, what as u32]).unwrap();
        let workers = 8;
        let wrong: usize = std::thread::scope(|s| {
            let (input, output, p, l) = (&input, &output, &p, &l);
            let tasks: Vec<_> = (0..workers)
                .map(|w| {
                    s.spawn(move || {
                        let mut wrong = 0;
                        let small = crate::small::y();
                        for i in (w..n).step_by(workers) {
                            let (a, b) = (number(&input[16 * i..16 * i + 8]), number(&input[16 * i + 8..16 * i + 16]));
                            let r = number(&output[8 * i..8 * i + 8]);
                            let yes = |b: bool| BigUint::from(b as u32);
                            let ok = match what {
                                0 => &r % p == &a * &b % p,
                                1 => &r % p == &a * &a % p,
                                2 => &r % p == (&a + &b) % p,
                                3 => &r % p == (&a + p * 4u32 - &b) % p,
                                4 => r == &a % p,
                                5 => &r % p == a.modpow(&(p - 2u32), p),
                                6 => &r % p == a.modpow(&((p - 5u32) / 8u32), p),
                                7 => r == number(&input[16 * i..16 * i + 16]) % l,
                                8 => r == yes(&a % p == &b % p),
                                9 => r == yes(small.contains(&a)),
                                10 => {
                                    let bytes: Vec<u8> = input[16 * i..16 * i + 8].iter().flat_map(|w| w.to_le_bytes()).collect();
                                    match CompressedEdwardsY(bytes.try_into().unwrap()).decompress() {
                                        None => r == yes(false),
                                        // minus the point: y stays, x changes its sign; the parity of x comes from the encoding, and x^2 (d y^2 + 1) = y^2 - 1
                                        Some(point) => {
                                            let back = (-point).compress().to_bytes();
                                            let y = number(&input[16 * i..16 * i + 8]) % (BigUint::from(1u32) << 255u32) % p;
                                            let d = BigUint::parse_bytes(b"37095705934669439343138083508754565189542113879843219016388785533085940283555", 10).unwrap();
                                            let yy = &y * &y % p;
                                            r < *p && (&r * &r % p * (&d * &yy + 1u32)) % p == (&yy + p - 1u32) % p && r.bit(0) == (back[31] >> 7 == 1)
                                        }
                                    }
                                }
                                _ => r == yes(a < b),
                            };
                            if !ok {
                                wrong += 1;
                                if wrong == 1 && w == 0 {
                                    println!("  {what}: a {a:x} b {b:x} gives {r:x}");
                                }
                            }
                        }
                        wrong
                    })
                })
                .collect();
            tasks.into_iter().map(|t| t.join().unwrap()).sum()
        });
        println!("part {name:10} {n:>9} cases, {wrong} wrong");
        bad += wrong;
    }
    // SHA-512 with every length and every place in a word
    let lengths: Vec<usize> = (0..=1400).chain([4031, 4032, 4096, 5000]).flat_map(|n| [n; 4]).collect();
    let (mut bytes, mut rows, mut want) = (vec![], vec![], vec![]);
    for (i, len) in lengths.iter().enumerate() {
        bytes.resize(bytes.len() + (i + bytes.len()) % 5, 0u8);
        let at = bytes.len();
        bytes.resize(at + 64 + len, 0);
        random.fill_bytes(&mut bytes[at..]);
        rows.extend([at as u32, at as u32 + 32, at as u32 + 64, *len as u32]);
        want.extend(Sha512::digest(&bytes[at..]).chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>());
    }
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let bytes: Vec<u32> = bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    let mut output = vec![0u32; want.len()];
    card.experiment(program, "probe_hash", &[&bytes, &rows], &mut output, lengths.len(), &[lengths.len() as u32]).unwrap();
    let wrong = output.chunks(16).zip(want.chunks(16)).filter(|(a, b)| a != b).count();
    if let Some(i) = output.chunks(16).zip(want.chunks(16)).position(|(a, b)| a != b) {
        println!("  first wrong hash: length {}, place {}", lengths[i], rows[4 * i]);
    }
    println!("part {:10} {:>9} cases, {wrong} wrong", "sha512", lengths.len());
    bad + wrong
}

pub fn speed(card: &Card, program: usize) {
    // a card that has rested is slow for a third of a second
    let (clock, mut output) = (std::time::Instant::now(), vec![0u32; 28_672 * 8]);
    while clock.elapsed().as_secs_f64() < 0.6 {
        card.experiment(program, "probe_speed", &[], &mut output, 28_672, &[28_672, 200, 0]).unwrap();
    }
    for (what, name) in ["mul", "sq", "add", "sub"].iter().enumerate() {
        let (threads, turns) = (28_672, 200);
        let mut times: Vec<f64> = (0..9).map(|_| card.experiment(program, "probe_speed", &[], &mut output, threads, &[threads as u32, turns, what as u32]).unwrap()).collect();
        times.sort_by(f64::total_cmp);
        println!("speed {name}: {:.1} thousand million a second (middle of 9)", threads as f64 * turns as f64 * 8.0 / times[4] / 1e9);
    }
}
