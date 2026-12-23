// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The hash of one large account, computed by several threads.
//!
//! The input is lamports, data, executable, owner, key, as in `AccountsDb::write_account_hash_input`. BLAKE3 hashes chunks of 1 KB and combines
//! them in a binary tree, so aligned pieces of 2^k chunks can be hashed on their own.

use {
    blake3::hazmat::{HasherExt, Mode, merge_subtrees_non_root, merge_subtrees_root_xof},
    solana_account::{AccountSharedData, ReadableAccount},
    solana_lattice_hash::lt_hash::LtHash,
    solana_pubkey::Pubkey,
    std::{
        cell::UnsafeCell,
        sync::atomic::{
            AtomicUsize,
            Ordering::{AcqRel, Relaxed},
        },
    },
};

const PIECE: usize = 64 << 10;

struct Value(UnsafeCell<[u8; 32]>);
// SAFETY: a piece belongs to the one thread that has taken its number; everybody else reads after `done` has reached the number of pieces
unsafe impl Sync for Value {}

pub struct Large {
    key: Pubkey,
    account: AccountSharedData,
    /// contents after the last write of the block (false: before the first one)
    pub new: bool,
    len: usize,
    pieces: Vec<Value>,
    next: AtomicUsize,
    done: AtomicUsize,
}

impl Large {
    pub fn wants(account: &AccountSharedData) -> bool {
        account.data().len() > 2 * PIECE && account.lamports() != 0
    }
    pub fn new(key: Pubkey, account: AccountSharedData, new: bool) -> Self {
        let len = 8 + account.data().len() + 65;
        let pieces = (0..len.div_ceil(PIECE)).map(|_| Value(UnsafeCell::new([0; 32]))).collect();
        Self { key, account, new, len, pieces, next: 0.into(), done: 0.into() }
    }
    pub fn is_open(&self) -> bool {
        self.next.load(Relaxed) < self.pieces.len()
    }
    /// The number of a piece that nobody else has, and whether it is the last one.
    pub fn take(&self) -> Option<(usize, bool)> {
        let k = self.next.fetch_add(1, AcqRel);
        (k < self.pieces.len()).then_some((k, k + 1 == self.pieces.len()))
    }
    /// Hash piece `k`. Whoever finishes the last one gets the hash of the account.
    pub fn work(&self, k: usize) -> Option<LtHash> {
        // SAFETY: `take` gives every number once
        unsafe { *self.pieces[k].0.get() = self.piece(k) };
        (self.done.fetch_add(1, AcqRel) + 1 == self.pieces.len()).then(|| self.hash())
    }
    /// the usual way, for tests
    pub fn check(&self, hash: &LtHash) {
        assert!(*hash == solana_accounts_db::accounts_db::AccountsDb::lt_hash_account(&self.account, &self.key).0, "tree hash");
    }

    fn piece(&self, k: usize) -> [u8; 32] {
        let (mut at, data) = (k * PIECE, self.account.data());
        let end = (at + PIECE).min(self.len);
        let head = self.account.lamports().to_le_bytes();
        let mut tail = [0u8; 65];
        tail[0] = u8::from(self.account.executable());
        tail[1..33].copy_from_slice(self.account.owner().as_ref());
        tail[33..].copy_from_slice(self.key.as_ref());
        let mut hasher = blake3::Hasher::new();
        if k == 0 {
            // BLAKE3 takes many chunks at once only if the input starts at a chunk: the first 16 in one slice
            let mut first = [0u8; 16 << 10];
            first[..8].copy_from_slice(&head);
            first[8..].copy_from_slice(&data[..(16 << 10) - 8]);
            hasher.update(&first);
            at = first.len();
        } else {
            hasher.set_input_offset(at as u64);
        }
        for (start, part) in [(8, data), (8 + data.len(), &tail[..])] {
            let (from, to) = (at.max(start), end.min(start + part.len()));
            if from < to {
                hasher.update(&part[from - start..to - start]);
            }
        }
        hasher.finalize_non_root()
    }
    fn hash(&self) -> LtHash {
        fn node(pieces: &[Value]) -> [u8; 32] {
            if pieces.len() == 1 {
                return unsafe { *pieces[0].0.get() };
            }
            let (left, right) = pieces.split_at(pieces.len().next_power_of_two() / 2);
            merge_subtrees_non_root(&node(left), &node(right), Mode::Hash)
        }
        let (left, right) = self.pieces.split_at(self.pieces.len().next_power_of_two() / 2);
        let mut out = [0u8; 2048];
        merge_subtrees_root_xof(&node(left), &node(right), Mode::Hash).fill(&mut out);
        LtHash(std::array::from_fn(|i| u16::from_le_bytes([out[2 * i], out[2 * i + 1]])))
    }
}

/// The tree against the usual way for lengths around all borders.
pub fn selftest() {
    use solana_account::WritableAccount;
    let mut x = 1u64;
    let mut random = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for i in 0..400usize {
        let len = match i % 4 {
            0 => 2 * PIECE + 1 + i,
            1 => (3 + i / 40) * PIECE - 73 + i % 9 - 4,
            2 => (3 + i / 40) * PIECE - 8 + i % 9 - 4,
            _ => 2 * PIECE + 1 + (random() as usize) % (20 * PIECE),
        };
        let mut account = AccountSharedData::new(random() | 1, 0, &Pubkey::new_from_array(std::array::from_fn(|_| random() as u8)));
        account.set_data_from_slice(&(0..len).map(|_| random() as u8).collect::<Vec<_>>());
        account.set_executable(i % 3 == 0);
        let large = Large::new(Pubkey::new_from_array(std::array::from_fn(|_| random() as u8)), account, true);
        let mut hash = None;
        while let Some((k, _)) = large.take() {
            hash = hash.or(large.work(k));
        }
        large.check(&hash.unwrap());
    }
}
