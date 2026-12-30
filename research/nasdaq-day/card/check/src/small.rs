// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

use num_bigint::BigUint;

/// y of the eight points whose order divides 8, below p
pub fn y() -> Vec<BigUint> {
    let p = (BigUint::from(1u32) << 255u32) - 19u32;
    let mut list: Vec<BigUint> = curve25519_dalek::constants::EIGHT_TORSION
        .iter()
        .map(|t| {
            let mut b = t.compress().to_bytes();
            b[31] &= 127;
            BigUint::from_bytes_le(&b)
        })
        .collect();
    list.sort();
    list.dedup();
    assert!(list.len() == 5 && list.iter().all(|y| *y < p));
    list
}
