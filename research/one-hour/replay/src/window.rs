// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The recorded blocks: a folder with flat files, written by the collector. Everything that the replay knows about its blocks comes from here.
//!
//! `slots.idx`     384 bytes per slot, the parent of the first block in front
//! `blocks.bin`    the blocks, each as the parts that its leader sent (perhaps packed with zstd)
//! `receipts.bin`  72 bytes per transaction: what the chain recorded as its result
//! `accounts.idx`, `accounts.bin`  every account that these blocks touch, as it was before the first of them
//! `parent/`       the bank in front of the first block, as in the snapshot
//! `window.json`   counts, sources and the SHA-256 of every file

use {
    memmap2::Mmap,
    serde_json::Value,
    sha2::{Digest, Sha256},
    solana_hash::Hash,
    solana_pubkey::Pubkey,
    std::{
        fs::File,
        os::fd::AsRawFd,
        path::{Path, PathBuf},
    },
};

const ROW: usize = 384;
pub const RECEIPT: usize = 72;
const ACCOUNT: usize = 104;

pub struct Row {
    pub slot: u64,
    pub parent: u64,
    pub skipped: bool,
    /// one zstd frame in blocks.bin; `unpacked` is then the length of the block itself
    pub packed: bool,
    pub parts: usize,
    pub at: u64,
    pub len: usize,
    pub unpacked: usize,
    /// number of the first transaction in receipts.bin
    pub first: u64,
    pub transactions: usize,
    pub failed: usize,
    pub signatures: u64,
    pub units: u64,
    pub height: u64,
    pub time: i64,
    pub leader: Pubkey,
    pub leader_vote: Pubkey,
    pub block_id: Hash,
    pub parent_id: Hash,
    pub bank_hash: Hash,
    pub blockhash: Hash,
}

pub struct Account<'a> {
    pub address: Pubkey,
    pub owner: Pubkey,
    pub lamports: u64,
    pub rent_epoch: u64,
    pub executable: bool,
    pub data: &'a [u8],
}

pub struct Window {
    pub dir: PathBuf,
    pub about: Value,
    /// the slot in front of the first block
    pub start: Row,
    /// all slots of the window that this run replays, skipped ones too
    pub rows: Vec<Row>,
    receipts: Mmap,
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn hash_at(b: &[u8], i: usize) -> Hash {
    Hash::new_from_array(b[i..i + 32].try_into().unwrap())
}
fn key_at(b: &[u8], i: usize) -> Pubkey {
    Pubkey::new_from_array(b[i..i + 32].try_into().unwrap())
}

fn row(b: &[u8]) -> Row {
    let flags = u32_at(b, 16);
    let len = u64_at(b, 32) as usize;
    let packed = flags & 2 != 0;
    Row {
        slot: u64_at(b, 0),
        parent: u64_at(b, 8),
        skipped: flags & 1 != 0,
        packed,
        parts: u32_at(b, 20) as usize,
        at: u64_at(b, 24),
        len,
        unpacked: if packed { u64_at(b, 296) as usize } else { len },
        first: u64_at(b, 40),
        transactions: u32_at(b, 48) as usize,
        failed: u32_at(b, 56) as usize,
        signatures: u32_at(b, 60).into(),
        units: u64_at(b, 64),
        height: u64_at(b, 72),
        time: i64::from_le_bytes(b[80..88].try_into().unwrap()),
        leader: key_at(b, 96),
        leader_vote: key_at(b, 128),
        block_id: hash_at(b, 160),
        parent_id: hash_at(b, 192),
        bank_hash: hash_at(b, 224),
        blockhash: hash_at(b, 256),
    }
}

/// The system forgets what it has kept of this file in memory. (It can not while the file is mapped.)
pub fn forget(path: &Path) {
    let file = File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
}

fn map(path: &Path) -> Mmap {
    let file = File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    unsafe { Mmap::map(&file) }.unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

impl Window {
    /// `count`: replay only so many slots.
    pub fn open(dir: &Path, count: Option<usize>) -> Self {
        let about: Value = serde_json::from_slice(&map(&dir.join("window.json"))).expect("window.json");
        let index = map(&dir.join("slots.idx"));
        assert_eq!(index.len() % ROW, 0, "slots.idx");
        let mut rows: Vec<Row> = index.chunks_exact(ROW).map(row).collect();
        let start = rows.remove(0);
        rows.truncate(count.unwrap_or(usize::MAX));
        assert!(!rows.is_empty(), "no blocks");
        // one chain: each block names the one before it, by slot and by block id
        let mut before = &start;
        let mut transactions = 0;
        for (i, r) in rows.iter().enumerate() {
            assert_eq!(r.slot, start.slot + 1 + i as u64, "slots.idx has a gap");
            if r.skipped {
                continue;
            }
            assert_eq!((r.parent, r.parent_id), (before.slot, before.block_id), "slot {} does not follow", r.slot);
            assert_eq!((r.first, r.height), (transactions, before.height + 1), "slot {}", r.slot);
            transactions += r.transactions as u64;
            before = r;
        }
        let receipts = map(&dir.join("receipts.bin"));
        assert!(receipts.len() as u64 >= transactions * RECEIPT as u64, "receipts.bin is too short");
        Self { dir: dir.to_path_buf(), about, start, rows, receipts }
    }
    pub fn blocks(&self) -> impl DoubleEndedIterator<Item = &Row> {
        self.rows.iter().filter(|r| !r.skipped)
    }
    pub fn row(&self, slot: u64) -> &Row {
        &self.rows[(slot - self.start.slot - 1) as usize]
    }
    pub fn transactions(&self) -> usize {
        self.blocks().map(|r| r.transactions).sum()
    }
    pub fn receipt(&self, n: u64) -> &[u8; RECEIPT] {
        self.receipts[n as usize * RECEIPT..][..RECEIPT].try_into().unwrap()
    }
    pub fn epoch(&self) -> u64 {
        self.about["epoch"].as_u64().expect("epoch in window.json")
    }
    pub fn shred_version(&self) -> u16 {
        self.about["shred_version"].as_u64().expect("shred_version in window.json") as u16
    }
    /// Not less than the bytes that all accounts take in storage files (136 for each and its data).
    pub fn size_of_accounts(&self) -> u64 {
        let length = |name| std::fs::metadata(self.dir.join(name)).expect(name).len();
        length("accounts.bin") + length("accounts.idx") * 136 / ACCOUNT as u64
    }
    /// Hands over every account that existed before the first block. Returns the addresses that are known not to have existed. The replay finds the
    /// memory free that the file took.
    pub fn accounts(&self, mut take: impl FnMut(Account)) -> Vec<Pubkey> {
        let (index, data) = (map(&self.dir.join("accounts.idx")), map(&self.dir.join("accounts.bin")));
        assert_eq!(index.len() % ACCOUNT, 0, "accounts.idx");
        let (mut last, mut absent) = (None, vec![]);
        for r in index.chunks_exact(ACCOUNT) {
            assert!(last < Some(&r[..32]), "accounts.idx is not sorted");
            last = Some(&r[..32]);
            if r[93] == 0 {
                absent.push(key_at(r, 0));
                continue;
            }
            let (at, len) = (u64_at(r, 80) as usize, u32_at(r, 88) as usize);
            take(Account {
                address: key_at(r, 0),
                owner: key_at(r, 32),
                lamports: u64_at(r, 64),
                rent_epoch: u64_at(r, 72),
                executable: r[92] == 1,
                data: &data[at..at + len],
            });
        }
        drop(data);
        forget(&self.dir.join("accounts.bin"));
        absent
    }
    /// Compares every file with the SHA-256 in window.json.
    pub fn check(&self) {
        let files = self.about["files"].as_object().expect("files in window.json");
        std::thread::scope(|s| {
            for (name, want) in files {
                s.spawn(move || {
                    let have = format!("{:x}", Sha256::digest(&map(&self.dir.join(name))[..]));
                    assert_eq!(want, &have, "{name} is not the file that window.json describes");
                });
            }
        });
    }
}
