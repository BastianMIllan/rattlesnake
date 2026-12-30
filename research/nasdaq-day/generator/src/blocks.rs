// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The blocks. Each one takes the place of a recorded block: its slot, its header, its footer with the certificates and the clock, and its tick stay; its
//! transactions are taken out, and swaps come in. Skipped slots stay skipped.

use {
    crate::{
        market::{Market, Names, Swap},
        pack::Packer,
        state::{AUTHORITY, PROGRAM, TOKEN},
        window::{Key, ROW, TICK, from58, is_footer, is_skipped, now, put32, put64, recorded_block, sha, split, table, tree, u32_at, u64_at},
    },
    ed25519_dalek::hazmat::raw_sign,
    rayon::prelude::*,
    sha2::Sha512,
    std::{
        cell::RefCell,
        fs::File,
        io::{BufWriter, Write},
        os::fd::AsRawFd,
        path::Path,
        sync::{LazyLock, mpsc::sync_channel},
        time::Duration,
    },
};

/// So many blocks are made at the same time. The transactions of a block name the blockhash that is exactly so many blocks old, seven seconds on Solana
/// today; those of the first group name the last hash of the recording before it. Solana accepts 150.
const GROUP: usize = 32;
/// Transactions in an entry, and entries in a part of the block.
const ENTRY: usize = 64;
const BATCH: usize = 16;
/// In front of the transactions of an entry: u64 1 (hashes), its hash, u64 number of transactions.
const HEAD: usize = 48;

/// The addresses that every swap names.
struct Fixed {
    authority: Key,
    token: Key,
    program: Key,
}
static FIXED: LazyLock<Fixed> = LazyLock::new(|| Fixed { authority: from58(AUTHORITY), token: from58(TOKEN), program: from58(PROGRAM) });

/// One signature, all other accounts are not signed for; so many are only read; number of accounts.
const FRONT_OF_PURCHASE: [u8; 4] = [1, 0, 4, 8];
const FRONT_OF_SALE: [u8; 4] = [1, 0, 2, 6];
/// Length of the transaction of a purchase, of a sale.
const BUY: usize = 65 + 4 + 8 * 32 + 32 + 1 + 17 + 17;
const SELL: usize = 65 + 4 + 6 * 32 + 32 + 1 + 15 + 15;

fn length(swap: &Swap) -> usize {
    if swap.buy { BUY } else { SELL }
}

/// Writes the transaction and signs it with the key of its trader.
fn transaction(out: &mut [u8], swap: &Swap, names: &Names, blockhash: &Key) {
    let (f, coin, who) = (&*FIXED, names.coin_of(swap.trader), &names.signers[swap.trader as usize]);
    let (front, message) = out.split_at_mut(65);
    let mut at = 0;
    let mut put = |b: &[u8]| {
        message[at..at + b.len()].copy_from_slice(b);
        at += b.len();
    };
    let (paid, least) = (swap.paid.to_le_bytes(), swap.least.to_le_bytes());
    if swap.buy {
        // the trader pays the pool, then the program sends the coins
        put(&FRONT_OF_PURCHASE);
        [&who.wallet, &coin.pool, &coin.vault, &who.purse, &f.authority, &f.token, &[0; 32], &f.program].iter().for_each(|k| put(*k));
        put(blockhash);
        put(&[2]);
        put(&[6, 2, 0, 1, 12, 2, 0, 0, 0]);
        put(&paid);
        put(&[7, 5, 1, 2, 3, 4, 5, 9, 1]);
    } else {
        // the trader sends the coins to the vault, then the program pays
        put(&FRONT_OF_SALE);
        [&who.wallet, &who.purse, &coin.vault, &coin.pool, &f.token, &f.program].iter().for_each(|k| put(*k));
        put(blockhash);
        put(&[2]);
        put(&[4, 3, 1, 2, 0, 9, 3]);
        put(&paid);
        put(&[5, 3, 3, 2, 0, 9, 2]);
    }
    put(&least);
    assert_eq!(at, message.len());
    front[0] = 1;
    front[1..].copy_from_slice(&raw_sign::<Sha512>(&who.secret, message, &who.public).to_bytes());
    front[33] ^= u8::from(swap.forged); // the lowest bit of the number S
}

/// What the frames of blocks.bin refer to: for every trader the addresses as a sale and as a purchase name them.
pub fn dictionary(names: &Names) -> Vec<u8> {
    let mut d = vec![];
    for (i, who) in names.signers.iter().enumerate().rev() {
        let coin = names.coin_of(i as u32);
        d.extend(FRONT_OF_SALE);
        [&who.wallet, &who.purse, &coin.vault, &coin.pool].iter().for_each(|k| d.extend(*k));
        d.extend(FRONT_OF_PURCHASE);
        [&who.wallet, &coin.pool, &coin.vault, &who.purse].iter().for_each(|k| d.extend(*k));
    }
    d
}

struct Entry {
    /// where it begins in the block, and how long it is
    at: usize,
    len: usize,
    /// the hash over its signatures
    tree: Key,
}

/// A block in the making.
struct Block {
    /// the rows of the slots that were skipped in front of it
    skipped: Vec<u8>,
    row: Vec<u8>,
    swaps: Vec<Swap>,
    bytes: Vec<u8>,
    entries: Vec<Entry>,
    /// the footer begins here
    tail: usize,
}

impl Block {
    /// Header, footer and tick of the recorded block, and room for the swaps between them.
    fn new(recorded: &File, skipped: Vec<u8>, mut row: Vec<u8>, swaps: Vec<Swap>) -> Self {
        let old = recorded_block(recorded, &row);
        let parts = split(&old);
        let [header, .., footer, tick] = parts[..] else { panic!("a block without header, footer and tick") };
        assert!(header[..8] == [0; 8] && !is_footer(header) && is_footer(footer) && tick.len() == TICK, "another order than header, entries, footer, tick");
        assert_eq!((u64_at(tick, 0), u64_at(tick, 8), u64_at(tick, 48)), (1, 1, 0), "the last part is one tick");

        let batch = |b: &[Swap]| 8 + b.chunks(ENTRY).map(|_| HEAD).sum::<usize>() + b.iter().map(length).sum::<usize>();
        let batches: Vec<&[Swap]> = swaps.chunks(ENTRY * BATCH).collect();
        let lengths: Vec<usize> = [header.len()].into_iter().chain(batches.iter().map(|b| batch(b))).chain([footer.len(), TICK]).collect();
        let mut bytes = vec![0; table(lengths.len()) + lengths.iter().sum::<usize>()];
        put32(&mut bytes, 0, lengths.len());
        lengths.iter().enumerate().for_each(|(i, len)| put32(&mut bytes, 4 + 4 * i, *len));
        let mut at = table(lengths.len());
        bytes[at..][..header.len()].copy_from_slice(header);
        at += header.len();
        let mut entries = vec![];
        for b in batches {
            put64(&mut bytes, at, b.len().div_ceil(ENTRY) as u64);
            at += 8;
            for e in b.chunks(ENTRY) {
                let len = HEAD + e.iter().map(length).sum::<usize>();
                put64(&mut bytes, at, 1);
                put64(&mut bytes, at + 40, e.len() as u64);
                entries.push(Entry { at, len, tree: [0; 32] });
                at += len;
            }
        }
        let tail = at;
        bytes[at..][..footer.len()].copy_from_slice(footer);
        bytes[at + footer.len()..].copy_from_slice(tick);
        put32(&mut row, 20, lengths.len());
        put32(&mut row, 48, swaps.len());
        put32(&mut row, 52, entries.len() + 1);
        put32(&mut row, 56, 0); // no swap fails
        put32(&mut row, 60, swaps.len());
        put64(&mut row, 64, 0); // compute units: fill.rs
        put32(&mut row, 288, header.len());
        put32(&mut row, 292, footer.len());
        put64(&mut row, 296, bytes.len() as u64);
        Self { skipped, row, swaps, bytes, entries, tail }
    }
    /// Writes and signs all transactions, and makes the hash over the signatures of every entry.
    fn sign(&mut self, names: &Names, blockhash: &Key) {
        let (mut rest, mut before) = (&mut self.bytes[..], 0);
        let mut work = Vec::with_capacity(self.entries.len());
        for (entry, swaps) in self.entries.iter_mut().zip(self.swaps.chunks(ENTRY)) {
            let (mine, after) = rest.split_at_mut(entry.at - before).1.split_at_mut(entry.len);
            (rest, before) = (after, entry.at + entry.len);
            work.push((mine, swaps, &mut entry.tree));
        }
        work.into_par_iter().for_each(|(bytes, swaps, tree_of)| {
            let mut signatures = Vec::with_capacity(ENTRY);
            let mut rest = &mut bytes[HEAD..];
            for swap in swaps {
                let (mine, after) = rest.split_at_mut(length(swap));
                rest = after;
                transaction(mine, swap, names, blockhash);
                signatures.push(&mine[1..65]);
            }
            *tree_of = tree(signatures.into_iter());
        });
    }
    /// The chain of hashes: every entry hangs on the one before it, and the last one is the blockhash.
    fn chain(&mut self, last: &mut Key) {
        for e in &self.entries {
            *last = sha(&[&last[..], &e.tree]);
            self.bytes[e.at + 8..e.at + 40].copy_from_slice(last);
        }
        *last = sha(&[&last[..]]);
        let tick = self.bytes.len() - TICK;
        self.bytes[tick + 16..tick + 48].copy_from_slice(last);
        self.row[256..288].copy_from_slice(last);
    }
}

/// Counts of the finished window, for window.json and for the last line.
#[derive(Default)]
pub struct Counts {
    pub slots: usize,
    pub blocks: usize,
    pub swaps: usize,
    pub entries: usize,
    pub unpacked: u64,
    pub packed: u64,
    /// in the block that has the most of them; a purchase costs more compute units than a sale
    pub purchases: usize,
}

pub struct Plan<'a> {
    pub from: &'a Path,
    pub to: &'a Path,
    pub swaps: usize,
    pub per_block: usize,
    /// for zstd, see pack.rs
    pub settings: &'a str,
    /// false: every block stands on its own, as in the recorded windows
    pub dictionary: bool,
    /// false: only to see how long it takes and how big it gets, no blocks.bin
    pub keep: bool,
    /// This swap gets a wrong signature. All hashes fit it, so only a look at the signature itself finds it.
    pub forge: Option<usize>,
    /// Others want to measure on this computer: take this file as a shared lock while working, and let it go for a moment after every group.
    pub quiet: Option<File>,
}

/// Writes slots.idx and blocks.bin. The market is afterwards as the last block leaves it.
pub fn write(plan: &Plan, names: &Names, market: &mut Market) -> Counts {
    let index = std::fs::read(plan.from.join("slots.idx")).expect("slots.idx");
    let recorded = File::open(plan.from.join("blocks.bin")).expect("blocks.bin");
    let place = if plan.keep { plan.to.join("blocks.bin") } else { "/dev/null".into() };
    let mut out = BufWriter::with_capacity(1 << 22, File::options().write(true).create(plan.keep).open(place).unwrap());
    let mut rows = index[..ROW].to_vec();
    let mut counts = Counts::default();
    let mut last: Key = index[256..288].try_into().unwrap();
    // the blockhashes of the group before
    let mut before = vec![last; GROUP];
    let dictionary = if plan.dictionary { dictionary(names) } else { vec![] };
    if plan.dictionary {
        std::fs::write(plan.to.join("blocks.dict"), &dictionary).unwrap();
    }
    // every thread prepares the dictionary once
    thread_local!(static PACKER: RefCell<Option<Packer>> = const { RefCell::new(None) });
    let pack = |b: Block| {
        let bytes = PACKER.with_borrow_mut(|p| p.get_or_insert_with(|| Packer::new(plan.settings, &dictionary)).pack(&b.bytes, b.tail));
        (b, bytes)
    };
    let (send, wishes) = sync_channel::<Vec<(Vec<u8>, Vec<u8>, Vec<Swap>)>>(2);
    let begin = now();
    std::thread::scope(|s| {
        // what the traders want: one after the other, because every price hangs on the swap before it
        s.spawn(move || {
            let (mut left, mut slots) = (plan.swaps, index[ROW..].chunks_exact(ROW));
            while left > 0 {
                let mut group = vec![];
                while left > 0 && group.len() < GROUP {
                    let mut skipped = vec![];
                    let row = loop {
                        let row = slots.next().expect("the recording has not so many blocks");
                        if !is_skipped(row) {
                            break row.to_vec();
                        }
                        skipped.extend(row);
                    };
                    let n = left.min(plan.per_block);
                    let mut swaps: Vec<Swap> = (0..n).map(|_| market.swap()).collect();
                    if let Some(s) = plan.forge.and_then(|f| swaps.get_mut(f.checked_sub(plan.swaps - left)?)) {
                        s.forged = true;
                    }
                    left -= n;
                    group.push((skipped, row, swaps));
                }
                // Solana takes a transaction only once, and two swaps with the same numbers and the same blockhash would be the same one
                let mut all: Vec<_> = group.iter().flat_map(|g: &(_, _, Vec<Swap>)| &g.2).map(|s| (s.trader, s.buy, s.paid, s.least)).collect();
                all.par_sort_unstable();
                assert!(all.windows(2).all(|w| w[0] != w[1]), "two swaps are the same");
                if send.send(group).is_err() {
                    return;
                }
            }
        });
        let mut finished: Option<Vec<Block>> = None;
        let mut told = begin;
        loop {
            let group = wishes.recv().ok();
            if finished.is_none() && group.is_none() {
                return;
            }
            if let Some(f) = &plan.quiet {
                assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH) }, 0);
            }
            // this group is signed while the one before it is packed
            let (packed, made) = rayon::join(
                || finished.take().unwrap_or_default().into_par_iter().with_max_len(1).map(pack).collect::<Vec<_>>(),
                || {
                    let blocks = group?.into_par_iter().zip(&before).map(|((skipped, row, swaps), blockhash)| {
                        let mut b = Block::new(&recorded, skipped, row, swaps);
                        b.sign(names, blockhash);
                        b
                    });
                    Some(blocks.collect::<Vec<_>>())
                },
            );
            finished = made;
            for (b, hash) in finished.iter_mut().flatten().zip(&mut before) {
                b.chain(&mut last);
                *hash = last;
            }
            for (mut b, bytes) in packed {
                counts.slots += b.skipped.len() / ROW + 1;
                rows.extend(&b.skipped);
                b.row[16] = 2; // packed
                put64(&mut b.row, 24, counts.packed);
                put64(&mut b.row, 32, bytes.len() as u64);
                put64(&mut b.row, 40, counts.swaps as u64);
                counts.blocks += 1;
                counts.swaps += b.swaps.len();
                counts.entries += u32_at(&b.row, 52);
                counts.unpacked += b.bytes.len() as u64;
                counts.purchases = counts.purchases.max(b.swaps.iter().filter(|s| s.buy).count());
                counts.packed += bytes.len().next_multiple_of(8) as u64;
                out.write_all(&bytes).unwrap();
                out.write_all(&[0; 8][..bytes.len().next_multiple_of(8) - bytes.len()]).unwrap();
                rows.extend(b.row);
            }
            if let Some(f) = &plan.quiet {
                assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) }, 0);
                std::thread::sleep(Duration::from_millis(3));
            }
            if now() - told >= 10.0 {
                told = now();
                println!("  {:.0} s: {} blocks, {} swaps, {:.0} MB", now() - begin, counts.blocks, counts.swaps, counts.packed as f64 / 1e6);
            }
        }
    });
    out.flush().unwrap();
    std::fs::write(plan.to.join("slots.idx"), rows).unwrap();
    counts
}
