// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Planted errors (--plant=WHAT:SLOT:N), to see that the replay finds them: one change in a receipt, in the bytes of a block, or in the state before
//! the first block. Those of the last group in `Plant::of_block`, and all but one of the state, give a block with a transaction that cannot even be
//! charged; then the whole block is invalid, whatever the engine has already done with it.

use {
    crate::{
        judge,
        reader::{self, Spoil, take_apart},
        window::Window,
    },
    bytes::Bytes,
    solana_account::Account,
    solana_entry::entry::{EntryView, next_hash},
    solana_hash::Hash,
    solana_pubkey::Pubkey,
    solana_transaction::versioned::VersionedTransaction,
    std::sync::{Arc, Mutex},
};

/// In the state: one lamport more on the account of the first leader; the payer of transaction N has only one lamport, does not exist, belongs to another
/// program; a lookup table of transaction N, or of the next one that has any, does not exist.
const STATE: [&str; 5] = ["account", "poor", "gone", "foreign", "table"];
/// In the bytes of a block: one bit or byte, the order of two parts, a missing part; or a transaction comes once more, the first one from number N on that
/// lives by a blockhash (twice), that uses a nonce (nonce), or that stood in the block before (again).
const BLOCK: [&str; 14] =
    ["signature", "transaction", "entry", "hashes", "order", "tick", "notick", "header", "certificate", "bankhash", "clock", "twice", "nonce", "again"];

#[derive(Clone)]
pub struct Plant {
    what: String,
    slot: u64,
    index: usize,
}

impl Plant {
    pub fn read(text: &str) -> Self {
        let mut words = text.split(':');
        let what = words.next().unwrap().to_string();
        let known = judge::field(&what).is_some() || STATE.contains(&what.as_str()) || BLOCK.contains(&what.as_str());
        assert!(known, "--plant={what}: there is no such error");
        let mut number = || words.next().map_or(0, |w| w.parse().expect("--plant=WHAT:SLOT:N"));
        Self { what, slot: number(), index: number() as usize }
    }

    /// The judge sees a receipt with a changed field.
    pub fn of_receipt(&self) -> Option<judge::Plant> {
        judge::field(&self.what).map(|field| judge::Plant { field, slot: self.slot, index: self.index })
    }

    /// A change of one account before the first block.
    pub fn of_state(&self, window: &Window) -> Option<(Pubkey, fn(&mut Account))> {
        let change: fn(&mut Account) = match self.what.as_str() {
            // the smallest possible error: the leader earns the fees, so his balance is hashed in the first block
            "account" => return Some((window.blocks().next().unwrap().leader, |a| a.lamports += 1)),
            "poor" => |a| a.lamports = 1,
            "gone" | "table" => |a| a.lamports = 0,
            "foreign" => |a| a.owner = solana_sdk_ids::vote::id(),
            _ => return None,
        };
        let mut transactions = reader::block(window, self.slot).into_iter().flat_map(|e| e.transactions).skip(self.index);
        let key = if self.what == "table" {
            transactions.find_map(|t| t.address_table_lookup_iter().next().map(|l| *l.account_key)).expect("a transaction with a lookup table")
        } else {
            transactions.next().expect("--plant=WHAT:SLOT:N, transaction N").static_account_keys()[0]
        };
        Some((key, change))
    }

    /// A change in the bytes of a block.
    pub fn of_block(self) -> Option<Spoil> {
        let Self { what, slot, index } = self;
        if !BLOCK.contains(&what.as_str()) {
            return None;
        }
        let before = Mutex::new(None);
        Some(Arc::new(move |s, parts: &mut Vec<Vec<u8>>| {
            if s != slot {
                if what == "again"
                    && s < slot
                    && let Some(found) = transaction(parts, index, false)
                {
                    *before.lock().unwrap() = Some(found);
                }
                return;
            }
            let batch = |parts: &Vec<Vec<u8>>, n: usize| (0..parts.len()).filter(|i| parts[*i][..8] != [0; 8]).nth(n).unwrap();
            let (first, footer) = (batch(parts, 0), parts.len() - 2);
            // a batch of entries: u64 number of entries, then for each u64 hashes, hash, u64 number of transactions, and these: u8 signatures, 64 bytes each ...
            match what.as_str() {
                "signature" => parts[first][8 + 48 + 1 + index] ^= 1,
                "transaction" => parts[first][8 + 48 + 1 + 64 + 40 + index] ^= 1,
                "entry" => parts[first][8 + 8 + index] ^= 1,
                "hashes" => parts[first][8] += 1,
                "order" => parts.swap(first, first + 1),
                "tick" => parts[footer + 1][8 + 8 + index] ^= 1,
                "notick" => drop(parts.pop()),
                "header" => parts[0][14 + index] ^= 1,
                // near the end of the footer is the list of the voters whose signature the last certificate holds
                "certificate" => *parts[footer].iter_mut().nth_back(20 + index).unwrap() ^= 1,
                // the footer: 8 zero bytes, u16 version, u8 kind, u16 length, u8 version, then bank hash (32) and time (8)
                "bankhash" => parts[footer][14 + index] ^= 1,
                "clock" => parts[footer][14 + 32 + index] ^= 1,
                "twice" | "nonce" => {
                    let found = transaction(parts, index, what == "nonce").expect("a transaction of this kind");
                    append(parts, &found)
                }
                "again" => append(parts, before.lock().unwrap().as_ref().expect("an earlier block with a transaction")),
                _ => unreachable!(),
            }
        }))
    }
}

fn entries(part: &[u8]) -> Vec<EntryView<Bytes>> {
    reader::entries(take_apart(Bytes::copy_from_slice(part)).expect("a recorded part"))
}

/// The first transaction from number `index` on (behind the last one counting starts again) that uses a nonce, or that does not; alone in an entry.
fn transaction(parts: &[Vec<u8>], index: usize, nonce: bool) -> Option<EntryView<Bytes>> {
    let alone = |e: EntryView<Bytes>| {
        let (num_hashes, hash) = (e.num_hashes, e.hash);
        e.transactions.into_iter().map(move |t| EntryView { num_hashes, hash, transactions: vec![t] })
    };
    let mut all: Vec<_> = parts.iter().flat_map(|p| entries(p)).flat_map(alone).collect();
    let found = (0..all.len()).map(|i| (index + i) % all.len()).find(|i| uses_nonce(&all[*i]) == nonce)?;
    Some(all.swap_remove(found))
}

/// The first instruction is AdvanceNonceAccount of the system program.
fn uses_nonce(alone: &EntryView<Bytes>) -> bool {
    let t = &alone.transactions[0];
    let first = t.instructions_iter().next();
    first.is_some_and(|i| t.static_account_keys()[i.program_id_index as usize] == solana_sdk_ids::system_program::id() && i.data.starts_with(&4u32.to_le_bytes()))
}

/// The transaction comes behind all others, in an entry of its own; the hashes from there on are right, only the footer knows nothing of it.
fn append(parts: &mut [Vec<u8>], alone: &EntryView<Bytes>) {
    let transaction = &alone.transactions[0];
    let (last, tick) = (parts.len() - 3, parts.len() - 1);
    let before = entries(&parts[last]).last().expect("a block with transactions").hash;
    // the hash of an entry depends only on the signatures
    let signatures = transaction.signatures().to_vec();
    let hash = next_hash(&before, 1, &[VersionedTransaction { signatures, ..Default::default() }]);
    let part = &mut parts[last];
    let number = u64::from_le_bytes(part[..8].try_into().unwrap()) + 1;
    part[..8].copy_from_slice(&number.to_le_bytes());
    part.extend([&1u64.to_le_bytes()[..], hash.as_ref(), &1u64.to_le_bytes(), transaction.data()].concat());
    let end: Hash = next_hash(&hash, 1, &[]);
    parts[tick][16..48].copy_from_slice(end.as_ref());
}
