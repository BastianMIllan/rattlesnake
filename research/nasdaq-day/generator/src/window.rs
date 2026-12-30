// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The files of a window: small helpers for the format that research/one-hour/data/FORMAT.md describes.

use {
    sha2::{Digest, Sha256},
    std::{fs::File, os::unix::fs::FileExt},
};

pub const ROW: usize = 384;
pub const RECEIPT: usize = 72;
pub const ACCOUNT: usize = 104;
/// A marker: 8 zero bytes, u16 1, u8 kind, u16 length of the rest, u8 1, content. The content of a footer (kind 0) begins with the bank hash.
pub const CONTENT: usize = 14;
/// A batch of entries with one tick and nothing else: u64 1, u64 1, hash, u64 0.
pub const TICK: usize = 56;

/// Seconds of the clock that nobody corrects. `std::time::Instant` follows the corrections of the time service, and in a virtual machine it can be wrong by
/// several percent.
pub fn now() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut t) }, 0);
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

pub type Key = [u8; 32];

pub fn u32_at(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
pub fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
pub fn put32(b: &mut [u8], i: usize, v: usize) {
    b[i..i + 4].copy_from_slice(&u32::try_from(v).unwrap().to_le_bytes());
}
pub fn put64(b: &mut [u8], i: usize, v: u64) {
    b[i..i + 8].copy_from_slice(&v.to_le_bytes());
}
pub fn is_skipped(row: &[u8]) -> bool {
    row[16] & 1 != 0
}

pub fn sha(parts: &[&[u8]]) -> Key {
    parts.iter().fold(Sha256::new(), |h, p| h.chain_update(p)).finalize().into()
}

/// The hash over the signatures of an entry: a tree, where the last one of a row stands alone twice.
pub fn tree<'a>(leaves: impl Iterator<Item = &'a [u8]>) -> Key {
    let mut row: Vec<Key> = leaves.map(|l| sha(&[&[0], l])).collect();
    while row.len() > 1 {
        row = row.chunks(2).map(|two| sha(&[&[1], &two[0], &two[two.len() - 1]])).collect();
    }
    row[0]
}

/// A block of `blocks.bin` as it was before it was packed. `row`: its row in slots.idx.
pub fn recorded_block(file: &File, row: &[u8]) -> Vec<u8> {
    let mut block = vec![0; u64_at(row, 32) as usize];
    file.read_exact_at(&mut block, u64_at(row, 24)).expect("blocks.bin");
    if row[16] & 2 == 0 {
        return block;
    }
    zstd::bulk::decompress(&block, u64_at(row, 296) as usize).expect("a packed block")
}

/// The parts of a block: u32 number, u32 length of each, zeros up to a multiple of 8, then the parts.
pub fn split(block: &[u8]) -> Vec<&[u8]> {
    let count = u32_at(block, 0);
    let mut at = table(count);
    let part = |i| {
        let len = u32_at(block, 4 * i);
        at += len;
        &block[at - len..at]
    };
    (1..=count).map(part).collect()
}

/// So long is the table in front of the parts.
pub fn table(parts: usize) -> usize {
    (4 + 4 * parts).next_multiple_of(8)
}

pub fn is_footer(part: &[u8]) -> bool {
    part[..11] == [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]
}

const LETTERS: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

pub fn from58(text: &str) -> Key {
    let mut key = [0; 32];
    for c in text.bytes() {
        let mut carry = LETTERS.iter().position(|x| *x == c).expect("an address") as u32;
        for d in key.iter_mut().rev() {
            carry += u32::from(*d) * 58;
            *d = carry as u8;
            carry >>= 8;
        }
        assert_eq!(carry, 0, "{text} is not an address");
    }
    key
}

pub fn to58(key: &Key) -> String {
    let mut digits: Vec<u8> = vec![];
    for byte in key {
        let mut carry = u32::from(*byte);
        for d in digits.iter_mut() {
            carry += u32::from(*d) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = key.iter().take_while(|b| **b == 0).count();
    digits.resize(digits.len() + zeros, 0);
    digits.iter().rev().map(|d| LETTERS[*d as usize] as char).collect()
}
