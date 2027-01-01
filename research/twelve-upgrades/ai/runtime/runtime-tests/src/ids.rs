// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The four features. Their addresses are written down here a second time, so that this crate also builds with an engine that does not know them.

use solana_pubkey::{Pubkey, pubkey};

/// CPI nesting depth 8
pub const DEPTH: u8 = 1;
/// too many instructions are noticed at once
pub const TRACE: u8 = 2;
/// 96 account locks for v1
pub const LOCKS: u8 = 4;
/// r3, r4, r5
pub const REGS: u8 = 8;
pub const ALL: u8 = 15;

pub const FOUR: [(u8, Pubkey); 4] = [
    (DEPTH, pubkey!("5mT3JqdhEGvkwQWJo7ZhdDyBybq4tQ4paVuy88EQbXUG")),
    (TRACE, pubkey!("4nQLW3YLbGYpB4q5FHsG7q7HWin2JBJWkPcFdny8woc6")),
    (LOCKS, pubkey!("28mfE1G1NQXsPZCEFSUe2YdX35v3ZVSKvqZBKQfq7HFp")),
    (REGS, pubkey!("3CUTmmop2yyFh4EEib8VPtefzjxmaytx1ZBgG8cNHyYw")),
];

pub fn name(set: u8) -> String {
    let names = ["0268", "0582", "0596", "0683"];
    let on: Vec<_> = (0..4).filter(|i| set >> i & 1 != 0).map(|i| names[i]).collect();
    if on.is_empty() { "none".into() } else { on.join("+") }
}
