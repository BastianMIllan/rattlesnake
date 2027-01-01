// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Tests of three upgrades of loader v3, each behind a feature of its own: SIMD-0648, SIMD-0684 and SIMD-0685.
//!
//! A `Scenario` is a list of accounts and of blocks of transactions. `run` executes it on real banks, in one of the ways in which this engine runs
//! transactions, with any of the three features active, and writes down everything that a validator has to agree on: result, logs, compute units,
//! inner instructions, return data and fee of each transaction, all accounts after each block, and the hash of each bank.

pub mod chain;
pub mod scenarios;
pub mod ways;

// the scheduler of the replay program, the same file: transactions of a block on several threads
#[allow(dead_code, clippy::all)]
#[path = "../../replay/src/large.rs"]
mod large;
#[allow(dead_code, clippy::all)]
#[path = "../../replay/src/stream.rs"]
mod stream;

use {solana_pubkey::Pubkey, std::str::FromStr};

/// Bits for the three features, in the order of their numbers.
pub const WRITE: u8 = 1;
pub const DEPLOY: u8 = 2;
pub const EXTEND: u8 = 4;
pub const ALL: u8 = 7;

/// The keys are those of the task, written down here once more: the tests must also build against an engine that does not know them.
pub fn new_features() -> [Pubkey; 3] {
    [
        "4HTm1B9tzg93rPyNdTBuaYXGE23zKuLQgaKKXbjYG3rf",
        "Dv7YVfbXb3FLm5s4nK2KgU1V39D5tCPU8QGLVfn1L599",
        "646WmqJeuJ8HTPyt7dZ6nVsYPGm2ZtF7gC6K9WWdFtMY",
    ]
    .map(|key| Pubkey::from_str(key).unwrap())
}
pub fn names(mask: u8) -> String {
    let all = [(WRITE, "0648"), (DEPLOY, "0684"), (EXTEND, "0685")];
    let on: Vec<_> = all.iter().filter(|x| mask & x.0 != 0).map(|x| x.1).collect();
    if on.is_empty() { "none".into() } else { on.join("+") }
}

pub fn elf(name: &str) -> &'static [u8] {
    match name {
        // calls another program with the data it is given
        "caller" => include_bytes!("../programs/caller.so"),
        // return 0, 7, 0; the last one has 30,000 bytes more
        "small" => include_bytes!("../programs/small.so"),
        "seven" => include_bytes!("../programs/seven.so"),
        "large" => include_bytes!("../programs/large.so"),
        _ => panic!("{name}"),
    }
}
